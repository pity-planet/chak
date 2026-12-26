//! SRT, WebVTT and plain text from timed lines, and back.

use ol_core::media::Cue;
use ol_core::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextFormat {
    Srt,
    Vtt,
    Txt,
}

impl TextFormat {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::Vtt => "vtt",
            Self::Txt => "txt",
        }
    }
}

fn clock(seconds: f64, separator: char) -> String {
    let ms = (seconds.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}{separator}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// Puts lines in order and shortens those that run into the next one. Fails on times that make no sense.
pub fn tidy(cues: &[Cue]) -> AppResult<Vec<Cue>> {
    let mut out: Vec<Cue> = cues
        .iter()
        .filter(|c| !c.text.trim().is_empty())
        // An empty line would end the entry early, and "-->" would start a new one.
        .map(|c| Cue {
            text: c
                .text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                .replace("-->", "→"),
            ..c.clone()
        })
        .collect();
    if out.iter().any(|c| !c.start.is_finite() || !c.end.is_finite() || c.start < 0.0 || c.end < c.start) {
        return Err(AppError::invalid("자막의 시작 시간과 끝 시간을 확인하세요."));
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    for i in 1..out.len() {
        let next = out[i].start;
        let c = &mut out[i - 1];
        c.end = c.end.min(next);
    }
    Ok(out)
}

pub fn write(cues: &[Cue], format: TextFormat) -> AppResult<String> {
    let cues = tidy(cues)?;
    let mut s = String::new();
    match format {
        TextFormat::Srt => {
            for (i, c) in cues.iter().enumerate() {
                let _ = write!(s, "{}\n{} --> {}\n{}\n\n", i + 1, clock(c.start, ','), clock(c.end, ','), c.text);
            }
        }
        TextFormat::Vtt => {
            s.push_str("WEBVTT\n\n");
            for c in &cues {
                let text = c.text.replace('&', "&amp;").replace('<', "&lt;");
                let _ = write!(s, "{} --> {}\n{text}\n\n", clock(c.start, '.'), clock(c.end, '.'));
            }
        }
        TextFormat::Txt => {
            for c in &cues {
                let _ = writeln!(s, "{}", c.text);
            }
        }
    }
    Ok(s)
}

/// Reads SRT or WebVTT, so an edited or existing subtitle file can be exported again.
pub fn parse(text: &str) -> AppResult<Vec<Cue>> {
    let time = |t: &str| -> Option<f64> {
        let t = t.split_whitespace().next()?.replace(',', ".");
        let parts: Vec<f64> = t.split(':').map(str::parse).collect::<Result<_, _>>().ok()?;
        match parts[..] {
            [h, m, s] => Some(h * 3600.0 + m * 60.0 + s),
            [m, s] => Some(m * 60.0 + s),
            _ => None,
        }
    };
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let vtt = text.starts_with("WEBVTT");
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let mut lines = block.lines().skip_while(|l| !l.contains("-->"));
        let Some((a, b)) = lines.next().and_then(|l| l.split_once("-->")) else { continue };
        let (Some(start), Some(end)) = (time(a.trim()), time(b.trim())) else {
            return Err(AppError::invalid("자막 시간 형식이 올바르지 않습니다."));
        };
        let body = lines.collect::<Vec<_>>().join("\n");
        let body = if vtt { body.replace("&lt;", "<").replace("&amp;", "&") } else { body };
        out.push(Cue { start, end, text: body });
    }
    if out.is_empty() {
        return Err(AppError::invalid("파일에서 자막을 찾지 못했습니다."));
    }
    tidy(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start: f64, end: f64, text: &str) -> Cue {
        Cue { start, end, text: text.into() }
    }

    #[test]
    fn overlaps_are_cut_and_order_is_fixed() {
        let c = tidy(&[cue(2.0, 4.0, "둘"), cue(0.0, 3.0, "하나"), cue(5.0, 6.0, "  ")]).unwrap();
        assert_eq!(c, [cue(0.0, 2.0, "하나"), cue(2.0, 4.0, "둘")]);
        assert!(tidy(&[cue(3.0, 1.0, "x")]).is_err());
        assert!(tidy(&[cue(f64::NAN, 1.0, "x")]).is_err());
    }

    #[test]
    fn exact_syntax() {
        let c = [cue(0.0, 1.5, "안녕하세요"), cue(3661.25, 3662.0, "a < b & c")];
        assert_eq!(
            write(&c, TextFormat::Srt).unwrap(),
            "1\n00:00:00,000 --> 00:00:01,500\n안녕하세요\n\n2\n01:01:01,250 --> 01:01:02,000\na < b & c\n\n"
        );
        assert!(write(&c, TextFormat::Vtt).unwrap().starts_with("WEBVTT\n\n00:00:00.000 --> 00:00:01.500\n"));
        assert!(write(&c, TextFormat::Vtt).unwrap().contains("a &lt; b &amp; c"));
        assert_eq!(write(&c, TextFormat::Txt).unwrap(), "안녕하세요\na < b & c\n");
    }

    #[test]
    fn both_formats_survive_a_round_trip() {
        let c = vec![cue(0.0, 1.5, "안녕"), cue(2.0, 3.0, "a < b\n둘째 줄")];
        for f in [TextFormat::Srt, TextFormat::Vtt] {
            assert_eq!(parse(&write(&c, f).unwrap()).unwrap(), c);
        }
        assert!(parse("no subtitles").is_err());
    }
}
