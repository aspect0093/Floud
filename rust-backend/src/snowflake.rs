use std::time::{SystemTime, UNIX_EPOCH};

pub fn generate() -> String {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let worker: i64 = rand::random::<i64>() & 1023;
    let sequence: i64 = rand::random::<i64>() & 4095;
    let id = ((time - 1288834974657) << 22) | (worker << 12) | sequence;
    id.to_string()
}