#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub insert: String,
    pub desc: &'static str,
    pub takes_arg: bool,
}

const COMMANDS: [(&str, &str, bool); 8] = [
    ("/help", "ดูคำสั่ง", false),
    ("/history", "ประวัติแชต", false),
    ("/effort", "ระดับการคิด", true),
    ("/context", "ดูบริบท", false),
    ("/compact", "สรุปประวัติเก่า", false),
    ("/clear", "เริ่มแชตใหม่", false),
    ("/delete", "ลบประวัติ", true),
    ("/exit", "ออก", false),
];

const EFFORTS: [(&str, &str); 4] = [("off", "ปิดการคิด"), ("low", "เร็ว"), ("medium", "ปานกลาง"), ("high", "ละเอียด")];

pub fn items(input: &str) -> Vec<Item> {
    if !input.starts_with('/') || input.contains('\n') {
        return Vec::new();
    }
    if let Some((cmd, arg)) = input.split_once(' ') {
        let arg = arg.trim().to_lowercase();
        return match cmd {
            "/effort" => EFFORTS
                .iter()
                .filter(|(name, _)| name.starts_with(&arg))
                .map(|(name, desc)| Item { insert: format!("/effort {name}"), desc, takes_arg: false })
                .collect(),
            "/delete" if "all".starts_with(&arg) => {
                vec![Item { insert: "/delete all".into(), desc: "ลบประวัติทั้งหมด", takes_arg: false }]
            }
            _ => Vec::new(),
        };
    }
    let needle = input[1..].to_lowercase();
    let needle = needle.as_str();
    let pick = |prefix: bool| {
        COMMANDS.iter().filter(move |(name, _, _)| {
            let body = &name[1..];
            if prefix { body.starts_with(needle) } else { !body.starts_with(needle) && body.contains(needle) }
        })
    };
    pick(true)
        .chain(pick(false))
        .map(|(name, desc, takes_arg)| Item { insert: (*name).to_string(), desc, takes_arg: *takes_arg })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(input: &str) -> Vec<String> {
        items(input).into_iter().map(|i| i.insert).collect()
    }

    #[test]
    fn slash_alone_lists_every_command() {
        assert_eq!(items("/").len(), COMMANDS.len());
    }

    #[test]
    fn prefix_matches_come_before_contains_matches() {
        assert_eq!(names("/h")[..2], ["/help", "/history"]);
        assert_eq!(names("/e")[..2], ["/effort", "/exit"]);
        assert_eq!(names("/ex")[0], "/exit");
        assert_eq!(names("/ompa"), ["/compact"]);
        assert_eq!(names("/ist"), ["/history"]);
    }

    #[test]
    fn plain_text_and_unknown_commands_show_nothing() {
        assert!(items("hello").is_empty());
        assert!(items("/zzz").is_empty());
        assert!(items("/help\nx").is_empty());
    }

    #[test]
    fn effort_options_appear_after_the_space_and_filter() {
        assert_eq!(names("/effort "), ["/effort off", "/effort low", "/effort medium", "/effort high"]);
        assert_eq!(names("/effort m"), ["/effort medium"]);
        assert!(items("/effort x").is_empty());
    }

    #[test]
    fn argument_commands_are_flagged() {
        assert!(items("/effort")[0].takes_arg && items("/delete")[0].takes_arg);
        assert!(!items("/help")[0].takes_arg);
        assert_eq!(names("/delete "), ["/delete all"]);
    }
}
