//! Weather from Open-Meteo, which needs no account. Only the name of the place goes out, and only when the user has
//! asked for weather.

use ol_core::{AppError, AppResult, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Weather {
    pub place: String,
    pub temperature: f64,
    pub feels_like: Option<f64>,
    pub humidity: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    /// Highest chance of rain today in percent.
    pub rain: Option<f64>,
    pub sky: String,
    /// Local times of day at the place, "HH:MM".
    pub sunrise: Option<String>,
    pub sunset: Option<String>,
    /// Kilometres per hour, and where it comes from in degrees.
    pub wind: Option<f64>,
    pub wind_from: Option<f64>,
    /// Temperature of each hour of the day.
    #[serde(default)]
    pub hours: Vec<f64>,
    #[serde(default)]
    pub forecast: Vec<Forecast>,
    #[serde(default)]
    pub hourly: Vec<(String, f64)>,
    /// When it was asked for, in Unix seconds.
    pub at_unix: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Forecast {
    pub day: String,
    pub sky: String,
    pub low: f64,
    pub high: f64,
}

fn encoded(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

pub fn place_url(name: &str) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(AppError::invalid("도시 이름을 입력하세요."));
    }
    Ok(format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=10&language=ko&format=json",
        encoded(name)
    ))
}

/// Two decimals are about a kilometre: enough for weather, too little for an address.
pub fn forecast_url(p: &Place) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m,wind_direction_10m&hourly=temperature_2m&daily=temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset,weather_code&forecast_days=5&timezone=auto",
        p.latitude, p.longitude
    )
}

fn json(body: &[u8]) -> AppResult<Value> {
    serde_json::from_slice(body).map_err(|_| AppError::internal("날씨를 불러오지 못했습니다. 잠시 뒤 다시 시도하세요."))
}

pub fn read_place(body: &[u8]) -> AppResult<Place> {
    let v = json(body)?;
    let all = v["results"].as_array().map(Vec::as_slice).unwrap_or_default();
    // The first answer may be a village of the same name, so the place with the most people is meant.
    let people = |h: &Value| h["population"].as_i64().unwrap_or(0);
    let hit = all.iter().rev().max_by_key(|h| people(h));
    let number = |k: &str| hit?.get(k)?.as_f64();
    match (hit.and_then(|h| h.get("name")?.as_str()), number("latitude"), number("longitude")) {
        (Some(name), Some(latitude), Some(longitude)) => Ok(Place { name: name.to_owned(), latitude, longitude }),
        _ => Err(AppError::new(ErrorCode::NotFound, "도시를 찾지 못했습니다. 이름을 확인하세요.")),
    }
}

/// Where a city is. Korean ones are known here; for the others the name goes to the place search.
pub fn find(name: &str, fetch: impl Fn(&str) -> AppResult<Vec<u8>>) -> AppResult<Place> {
    match crate::cities::known(name) {
        Some(p) => Ok(p),
        None => read_place(&fetch(&place_url(name)?)?),
    }
}

pub fn read_forecast(p: &Place, body: &[u8], at_unix: i64) -> AppResult<Weather> {
    let v = json(body)?;
    let number = |at: &str| v.pointer(at).and_then(Value::as_f64);
    // "2026-12-25T07:43"
    let clock = |at: &str| {
        let t = v.pointer(at)?.as_str()?.split_once('T')?.1.get(..5)?;
        (t.as_bytes()[2] == b':').then(|| t.to_owned())
    };
    let temperature = number("/current/temperature_2m")
        .ok_or_else(|| AppError::internal("날씨를 불러오지 못했습니다. 잠시 뒤 다시 시도하세요."))?;
    Ok(Weather {
        place: p.name.clone(),
        temperature,
        feels_like: number("/current/apparent_temperature"),
        humidity: number("/current/relative_humidity_2m"),
        high: number("/daily/temperature_2m_max/0"),
        low: number("/daily/temperature_2m_min/0"),
        rain: number("/daily/precipitation_probability_max/0"),
        sky: sky(v.pointer("/current/weather_code").and_then(Value::as_i64)).to_owned(),
        sunrise: clock("/daily/sunrise/0"),
        sunset: clock("/daily/sunset/0"),
        wind: number("/current/wind_speed_10m"),
        wind_from: number("/current/wind_direction_10m"),
        forecast: (0..5)
            .filter_map(|i| {
                Some(Forecast {
                    day: v.pointer(&format!("/daily/time/{i}"))?.as_str()?.to_owned(),
                    sky: sky(v.pointer(&format!("/daily/weather_code/{i}")).and_then(Value::as_i64)).into(),
                    low: number(&format!("/daily/temperature_2m_min/{i}"))?,
                    high: number(&format!("/daily/temperature_2m_max/{i}"))?,
                })
            })
            .collect(),
        hourly: (0..120)
            .filter_map(|i| {
                Some((
                    v.pointer(&format!("/hourly/time/{i}"))?.as_str()?.into(),
                    number(&format!("/hourly/temperature_2m/{i}"))?,
                ))
            })
            .collect(),
        hours: v
            .pointer("/hourly/temperature_2m")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |l| l.iter().take(24).filter_map(Value::as_f64).collect()),
        at_unix,
    })
}

/// WMO weather codes.
fn sky(code: Option<i64>) -> &'static str {
    match code {
        Some(0) => "맑음",
        Some(1 | 2) => "구름 조금",
        Some(3) => "흐림",
        Some(45 | 48) => "안개",
        Some(51..=57) => "이슬비",
        Some(61..=67 | 80..=82) => "비",
        Some(71..=77 | 85 | 86) => "눈",
        Some(95..=99) => "뇌우",
        _ => "알 수 없음",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_name_and_a_rough_spot_go_out() {
        let u = place_url(" 서울 & 부산?key=1 ").unwrap();
        assert!(u.contains("name=%EC%84%9C%EC%9A%B8%20%26%20") && !u.contains("?key"));
        assert!(place_url("  ").is_err());
        let p = Place { name: "x".into(), latitude: 37.566_535, longitude: 126.977_969 };
        assert!(forecast_url(&p).contains("latitude=37.57&longitude=126.98"));
    }

    #[test]
    fn answers_in_the_documented_shape() {
        let p = read_place(r#"{"results":[{"id":1,"name":"서울","latitude":37.566,"longitude":126.9784}]}"#.as_bytes())
            .unwrap();
        // Of several places with one name the largest is meant, and of equals the first.
        let two = br#"{"results":[{"name":"a","latitude":1.0,"longitude":1.0},{"name":"b","latitude":2.0,"longitude":2.0,"population":900}]}"#;
        assert_eq!(read_place(two).unwrap().name, "b");
        let same =
            br#"{"results":[{"name":"a","latitude":1.0,"longitude":1.0},{"name":"b","latitude":2.0,"longitude":2.0}]}"#;
        assert_eq!(read_place(same).unwrap().name, "a");
        // A Korean city needs nobody to look it up.
        let nobody = |_: &str| Err(AppError::internal("asked"));
        assert!(find("서울", nobody).is_ok() && find("파리", nobody).is_err() && find(" ", nobody).is_err());
        let w = read_forecast(&p, br#"{"current":{"temperature_2m":-3.4,"apparent_temperature":-8.1,"relative_humidity_2m":40,"weather_code":71,"wind_speed_10m":7.2,"wind_direction_10m":310},"hourly":{"temperature_2m":[-6,-5.5]},"daily":{"sunrise":["2026-12-25T07:43"],"sunset":["x"],"temperature_2m_max":[1.2],"temperature_2m_min":[-7.0],"precipitation_probability_max":[60]}}"#, 5).unwrap();
        assert_eq!((w.sky.as_str(), w.temperature, w.rain), ("눈", -3.4, Some(60.0)));
        assert_eq!((w.sunrise.as_deref(), w.sunset, w.wind_from), (Some("07:43"), None, Some(310.0)));
        assert_eq!(w.hours, [-6.0, -5.5]);
        let sample = br#"{
            "current":{"temperature_2m":5},
            "hourly":{"time":["2026-12-25T23:00","2026-12-26T00:00"],"temperature_2m":[0,-2]},
            "daily":{"time":["2026-12-25","2026-12-26"],"weather_code":[0,71],
                     "temperature_2m_min":[0,-3],"temperature_2m_max":[5,1]}
        }"#;
        let days = read_forecast(&p, sample, 5).unwrap();
        assert_eq!(days.forecast.len(), 2);
        assert_eq!(days.forecast[1].low, -3.);
        assert_eq!(days.hourly[1], ("2026-12-26T00:00".into(), -2.));
        // Answers kept by earlier versions have none of this.
        let old = r#"{"place":"서울","temperature":1.0,"feelsLike":null,"humidity":null,"high":null,"low":null,"rain":null,"sky":"맑음","atUnix":5}"#;
        assert_eq!(serde_json::from_str::<Weather>(old).unwrap().sunrise, None);
        assert!(
            read_place(b"{}").is_err()
                && read_forecast(&p, b"<html>", 0).is_err()
                && read_forecast(&p, b"{}", 0).is_err()
        );
    }
}
