//! 지금 시각. 엔진과 연습 모드는 시각을 여기서만 얻는다.
//! 테스트는 시계를 멈춰 두고 원하는 만큼 돌려서, 몇 분에 걸친 흐름을 기다리지 않고 확인한다.

use chrono::{DateTime, Local, Utc};

#[cfg(not(test))]
pub fn now() -> DateTime<Utc> {
    Utc::now()
}

pub fn local() -> DateTime<Local> {
    now().with_timezone(&Local)
}

#[cfg(test)]
thread_local! {
    // 테스트마다 스레드가 달라서 서로의 시계를 건드리지 않는다
    static FAKE: std::cell::Cell<Option<DateTime<Utc>>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub fn now() -> DateTime<Utc> {
    FAKE.with(|f| f.get()).unwrap_or_else(Utc::now)
}

/// 이 스레드의 시계를 `at`에 멈춘다.
#[cfg(test)]
pub fn set(at: DateTime<Utc>) {
    FAKE.with(|f| f.set(Some(at)));
}
