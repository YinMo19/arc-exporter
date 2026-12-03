use serde_json::Value;

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub struct Layout {
    pub width: u16,
    pub height: u16,
    pub size: u16,
    pub spacing: u16,
    pub alignment: [u8; 2],
    pub overflow: bool,
    pub font: String,
}
impl Layout {
    pub fn from_args(a: &[Value]) -> Self {
        let n = |i: usize, default: f64| a.get(i).and_then(Value::as_f64).unwrap_or(default);
        let alignment = a
            .get(5)
            .and_then(Value::as_str)
            .unwrap_or("MiddleCenter")
            .to_ascii_lowercase();
        Self {
            width: n(1, 0.).clamp(0., 4096.) as u16,
            height: n(2, 0.).clamp(0., 4096.) as u16,
            size: n(3, 32.).clamp(1., 512.) as u16,
            spacing: (100. * n(4, 1.)).clamp(1., 1000.) as u16,
            alignment: [
                if alignment.ends_with("left") {
                    0
                } else if alignment.ends_with("right") {
                    2
                } else {
                    1
                },
                if alignment.starts_with("upper") {
                    0
                } else if alignment.starts_with("lower") {
                    2
                } else {
                    1
                },
            ],
            overflow: a.get(6).and_then(Value::as_bool).unwrap_or(false),
            font: a.get(7).and_then(Value::as_str).unwrap_or("").to_owned(),
        }
    }
}
