use serde::Serialize;
use serde_json::Value;
use std::sync::{Mutex, PoisonError, RwLock};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    #[serde(rename = "type")]
    pub kind: String,
    pub revision: u64,
    pub emitted_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    pub payload: Value,
}

type Subscriber = Box<dyn Fn(&Event) + Send + Sync>;

/// Delivers events in revision order. A subscriber must not publish from inside its callback.
#[derive(Default)]
pub struct EventBus {
    revision: Mutex<u64>,
    subscribers: RwLock<Vec<Subscriber>>,
}

impl EventBus {
    pub fn subscribe(&self, f: impl Fn(&Event) + Send + Sync + 'static) {
        self.subscribers.write().unwrap_or_else(PoisonError::into_inner).push(Box::new(f));
    }

    pub fn publish(&self, kind: &str, request_id: Option<&str>, payload: Value) -> u64 {
        // The lock is held while delivering so that two threads cannot deliver out of order.
        let mut rev = self.revision.lock().unwrap_or_else(PoisonError::into_inner);
        *rev += 1;
        let event = Event {
            kind: kind.to_owned(),
            revision: *rev,
            emitted_at: crate::now_rfc3339(),
            request_id: request_id.map(str::to_owned),
            payload,
        };
        for s in self.subscribers.read().unwrap_or_else(PoisonError::into_inner).iter() {
            s(&event);
        }
        event.revision
    }

    pub fn revision(&self) -> u64 {
        *self.revision.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn concurrent_publish_is_delivered_in_revision_order() {
        let bus = Arc::new(EventBus::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        bus.subscribe(move |e| sink.lock().unwrap().push(e.revision));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let bus = bus.clone();
                std::thread::spawn(move || {
                    for _ in 0..50 {
                        bus.publish("t", None, Value::Null);
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(*seen.lock().unwrap(), (1..=200).collect::<Vec<u64>>());
    }
}
