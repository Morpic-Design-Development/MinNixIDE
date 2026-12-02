#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Effort {
    #[default]
    Off,
    Low,
    Medium,
    High,
}

impl Effort {
    pub fn parse(s: &str) -> Option<Effort> {
        match s.trim().to_lowercase().as_str() {
            "off" | "none" | "ปิด" => Some(Effort::Off),
            "low" | "เร็ว" => Some(Effort::Low),
            "medium" | "med" | "ปานกลาง" => Some(Effort::Medium),
            "high" | "ละเอียด" => Some(Effort::High),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Effort::Off => "off",
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Effort::Off => "ปิด",
            Effort::Low => "เร็ว",
            Effort::Medium => "ปานกลาง",
            Effort::High => "ละเอียด",
        }
    }

    pub fn api(self) -> Option<&'static str> {
        match self {
            Effort::Off => None,
            other => Some(other.key()),
        }
    }

    pub fn next(self) -> Effort {
        match self {
            Effort::Off => Effort::Low,
            Effort::Low => Effort::Medium,
            Effort::Medium => Effort::High,
            Effort::High => Effort::Off,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_off_low_medium_high_off() {
        let mut e = Effort::Off;
        let seen: Vec<_> = (0..5).map(|_| { let k = e.key(); e = e.next(); k }).collect();
        assert_eq!(seen, ["off", "low", "medium", "high", "off"]);
    }

    #[test]
    fn off_sends_no_effort_to_the_server() {
        assert_eq!(Effort::Off.api(), None);
        assert_eq!(Effort::High.api(), Some("high"));
    }

    #[test]
    fn parses_english_and_thai_names() {
        assert_eq!(Effort::parse("MEDIUM"), Some(Effort::Medium));
        assert_eq!(Effort::parse("ละเอียด"), Some(Effort::High));
        assert_eq!(Effort::parse("none"), Some(Effort::Off));
        assert_eq!(Effort::parse("x"), None);
    }
}
