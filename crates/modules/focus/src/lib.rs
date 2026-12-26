use ol_core::{AppError, AppResult};
use serde::{Deserialize, Serialize};
pub mod calc;
pub mod cities;
pub mod days;
pub mod habits;
pub mod ics;
pub mod notes;
pub mod units;
pub mod usage;
pub mod weather;
fn invalid() -> AppError {
    AppError::invalid("입력한 내용을 확인하세요.")
}
fn finite(x: f64) -> AppResult<f64> {
    x.is_finite().then_some(x).ok_or_else(invalid)
}
#[cfg(test)]
mod tests;
