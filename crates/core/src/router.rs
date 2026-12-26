use crate::{AppError, AppResult, ErrorCode, ModuleId, Request, Response, Source};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

const REMEMBERED_REQUESTS: usize = 1024;

#[derive(Debug, Clone, Copy)]
pub struct CommandSpec {
    pub name: &'static str,
    /// The command is refused while this module is off.
    pub module: Option<ModuleId>,
    /// Mutating commands run at most once per request ID.
    pub mutating: bool,
    pub sources: &'static [Source],
    pub allowed_when_paused: bool,
}

pub struct CallContext<'a> {
    pub request_id: &'a str,
    pub source: Source,
    pub actor_id: Option<&'a str>,
}

/// What the ledger may hold: identifiers, outcome and duration. Never arguments or content.
#[derive(Debug, Clone, PartialEq)]
pub struct LedgerEntry {
    pub request_id: String,
    pub command: String,
    pub source: Source,
    pub outcome: &'static str,
    pub duration_ms: u64,
}

pub trait Gate: Send + Sync {
    fn paused(&self) -> bool;
    fn module_enabled(&self, module: ModuleId) -> bool;
    fn record(&self, entry: LedgerEntry);
}

type Handler = Box<dyn Fn(&CallContext, Value) -> AppResult<Value> + Send + Sync>;

#[derive(Default)]
struct Remembered {
    order: VecDeque<String>,
    /// `None` while the first call is still running.
    entries: HashMap<String, (String, Option<Response>)>,
}

pub struct Router {
    gate: Box<dyn Gate>,
    commands: HashMap<&'static str, (CommandSpec, Handler)>,
    remembered: Mutex<Remembered>,
}

pub fn parse_args<T: DeserializeOwned>(args: Value) -> AppResult<T> {
    serde_json::from_value(args).map_err(|_| AppError::invalid("입력한 값이 올바르지 않습니다."))
}

impl Router {
    pub fn new(gate: Box<dyn Gate>) -> Self {
        Self { gate, commands: HashMap::new(), remembered: Mutex::default() }
    }

    pub fn register(
        &mut self,
        spec: CommandSpec,
        handler: impl Fn(&CallContext, Value) -> AppResult<Value> + Send + Sync + 'static,
    ) {
        let previous = self.commands.insert(spec.name, (spec, Box::new(handler)));
        debug_assert!(previous.is_none(), "duplicate command {}", spec.name);
    }

    pub fn dispatch(&self, raw: Value) -> Response {
        let echo = raw.get("requestId").and_then(Value::as_str).unwrap_or("invalid").chars().take(64).collect();
        let req = match Request::parse(raw) {
            Ok(r) => r,
            Err(e) => return Response { request_id: echo, result: Err(e) },
        };
        let started = Instant::now();
        let response = self.run(&req);
        // Unknown names come from outside, so they are not copied into the ledger.
        let command = self.commands.get(req.command.as_str()).map_or("unknown", |(s, _)| s.name);
        self.gate.record(LedgerEntry {
            request_id: req.request_id,
            command: command.to_owned(),
            source: req.source,
            outcome: response.result.as_ref().map_or_else(|e| e.code.as_str(), |_| "ok"),
            duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        });
        response
    }

    fn remembered(&self) -> MutexGuard<'_, Remembered> {
        self.remembered.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(&self, req: &Request) -> Response {
        let reply = |result| Response { request_id: req.request_id.clone(), result };
        let Some((spec, handler)) = self.commands.get(req.command.as_str()) else {
            return reply(Err(AppError::new(ErrorCode::NotFound, "지원하지 않는 작업입니다.")));
        };
        if !spec.sources.contains(&req.source) {
            return reply(Err(AppError::new(ErrorCode::SecurityDenied, "여기에서는 할 수 없는 작업입니다.")));
        }
        if self.gate.paused() && !spec.allowed_when_paused {
            return reply(Err(AppError::new(
                ErrorCode::Conflict,
                "모든 기능이 일시 정지되어 있습니다. 설정에서 해제하세요.",
            )));
        }
        if let Some(m) = spec.module {
            if !self.gate.module_enabled(m) {
                return reply(Err(AppError::new(
                    ErrorCode::PermissionDenied,
                    format!("{} 기능이 꺼져 있습니다. 설정에서 켜세요.", m.label()),
                )));
            }
        }
        let ctx = CallContext { request_id: &req.request_id, source: req.source, actor_id: req.actor_id.as_deref() };
        if !spec.mutating {
            return reply(handler(&ctx, req.args.clone()));
        }

        // Actor is part of the key so one paired device cannot read another's result.
        let key = format!("{}/{}/{}", req.source.as_str(), req.actor_id.as_deref().unwrap_or(""), req.request_id);
        let fingerprint = format!("{} {}", req.command, req.args);
        {
            let mut mem = self.remembered();
            match mem.entries.get(&key) {
                Some((f, _)) if *f != fingerprint => {
                    return reply(Err(AppError::new(ErrorCode::Conflict, "이미 다른 명령에 쓰인 요청 식별자입니다.")));
                }
                Some((_, Some(done))) => return done.clone(),
                Some((_, None)) => return reply(Err(AppError::new(ErrorCode::Conflict, "이미 처리 중인 요청입니다."))),
                None => {}
            }
            // Oldest first, but never one that is still running.
            while mem.order.len() >= REMEMBERED_REQUESTS {
                let done = |k: &String| mem.entries.get(k).is_none_or(|(_, r)| r.is_some());
                let Some(i) = mem.order.iter().position(done) else { break };
                if let Some(old) = mem.order.remove(i) {
                    mem.entries.remove(&old);
                }
            }
            mem.order.push_back(key.clone());
            mem.entries.insert(key.clone(), (fingerprint, None));
        }
        let response = reply(handler(&ctx, req.args.clone()));
        if let Some(e) = self.remembered().entries.get_mut(&key) {
            e.1 = Some(response.clone());
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Arc;

    #[derive(Default)]
    struct TestGate {
        paused: AtomicBool,
        module: AtomicBool,
        ledger: Mutex<Vec<LedgerEntry>>,
    }
    struct Shared(Arc<TestGate>);
    impl Gate for Shared {
        fn paused(&self) -> bool {
            self.0.paused.load(Ordering::SeqCst)
        }
        fn module_enabled(&self, _: ModuleId) -> bool {
            self.0.module.load(Ordering::SeqCst)
        }
        fn record(&self, e: LedgerEntry) {
            self.0.ledger.lock().unwrap().push(e);
        }
    }

    fn setup() -> (Router, Arc<TestGate>, Arc<AtomicU32>) {
        let gate = Arc::new(TestGate::default());
        let runs = Arc::new(AtomicU32::new(0));
        let mut r = Router::new(Box::new(Shared(gate.clone())));
        let spec = |name, module, mutating, sources| CommandSpec {
            name,
            module,
            mutating,
            sources,
            allowed_when_paused: false,
        };
        let n = runs.clone();
        r.register(spec("t.add", None, true, &[Source::LocalUi, Source::Remote]), move |_, a| {
            Ok(json!({"n": n.fetch_add(1, Ordering::SeqCst) + 1, "args": a}))
        });
        r.register(spec("t.module", Some(ModuleId::File), false, &[Source::LocalUi]), |_, _| Ok(Value::Null));
        (r, gate, runs)
    }
    fn req(id: &str, command: &str, args: Value) -> Value {
        json!({"schemaVersion": 1, "requestId": id, "command": command, "args": args, "source": "local-ui"})
    }
    fn code(r: &Response) -> ErrorCode {
        r.result.as_ref().unwrap_err().code
    }

    #[test]
    fn malformed_requests_are_rejected() {
        let (r, gate, _) = setup();
        let mut extra = req("a", "t.add", json!({}));
        extra["surprise"] = json!(1);
        let mut version = req("a", "t.add", json!({}));
        version["schemaVersion"] = json!(2);
        for bad in [
            json!(null),
            extra,
            version,
            req("", "t.add", json!({})),
            req("has space", "t.add", json!({})),
            req("a", "t.add", json!("x".repeat(70_000))),
        ] {
            assert_eq!(code(&r.dispatch(bad)), ErrorCode::InvalidInput);
        }
        assert!(gate.ledger.lock().unwrap().is_empty());
    }

    #[test]
    fn unknown_command_is_refused_and_its_name_not_logged() {
        let (r, gate, _) = setup();
        assert_eq!(code(&r.dispatch(req("a", "rm -rf /secret", json!({})))), ErrorCode::NotFound);
        assert_eq!(gate.ledger.lock().unwrap()[0].command, "unknown");
    }

    #[test]
    fn repeated_mutation_runs_once() {
        let (r, _, runs) = setup();
        let first = r.dispatch(req("a", "t.add", json!({"x": 1})));
        assert_eq!(first, r.dispatch(req("a", "t.add", json!({"x": 1}))));
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert_eq!(code(&r.dispatch(req("a", "t.add", json!({"x": 2})))), ErrorCode::Conflict);
    }

    #[test]
    fn remembered_requests_are_bounded() {
        let (r, _, _) = setup();
        for i in 0..REMEMBERED_REQUESTS * 2 {
            r.dispatch(req(&format!("id-{i}"), "t.add", json!({})));
        }
        assert_eq!(r.remembered().entries.len(), REMEMBERED_REQUESTS);
    }

    #[test]
    fn remote_needs_actor_and_an_allowed_command() {
        let (r, _, _) = setup();
        let mut q = req("a", "t.add", json!({}));
        q["source"] = json!("remote");
        assert_eq!(code(&r.dispatch(q.clone())), ErrorCode::SecurityDenied);
        q["actorId"] = json!("phone-1");
        assert!(r.dispatch(q.clone()).result.is_ok());
        q["command"] = json!("t.module");
        assert_eq!(code(&r.dispatch(q)), ErrorCode::SecurityDenied);
    }

    #[test]
    fn module_and_pause_gates() {
        let (r, gate, _) = setup();
        assert_eq!(code(&r.dispatch(req("a", "t.module", json!({})))), ErrorCode::PermissionDenied);
        gate.module.store(true, Ordering::SeqCst);
        assert!(r.dispatch(req("b", "t.module", json!({}))).result.is_ok());
        gate.paused.store(true, Ordering::SeqCst);
        assert_eq!(code(&r.dispatch(req("c", "t.module", json!({})))), ErrorCode::Conflict);
    }

    #[test]
    fn response_shape_matches_contract() {
        let (r, _, _) = setup();
        let ok = serde_json::to_value(r.dispatch(req("a", "t.add", json!({})))).unwrap();
        assert_eq!((&ok["ok"], &ok["requestId"]), (&json!(true), &json!("a")));
        let err = serde_json::to_value(r.dispatch(req("b", "nope", json!({})))).unwrap();
        assert_eq!((&err["ok"], &err["code"]), (&json!(false), &json!("NotFound")));
    }

    #[test]
    fn retries_are_scoped_to_the_remote_actor() {
        let (r, _, runs) = setup();
        let mut q = req("same", "t.add", json!({}));
        q["source"] = json!("remote");
        q["actorId"] = json!("phone-1");
        let first = r.dispatch(q.clone());
        assert!(first.result.is_ok());
        q["actorId"] = json!("phone-2");
        assert!(r.dispatch(q.clone()).result.is_ok());
        q["actorId"] = json!("phone-1");
        assert_eq!(r.dispatch(q), first);
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }
}
