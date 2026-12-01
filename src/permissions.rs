use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Edit,
    Shell(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Ask,
    Deny,
}

pub struct Permissions {
    interactive: bool,
    edits_allowed: bool,
    shell_allowed: bool,
    shell_commands: HashSet<String>,
}

impl Permissions {
    pub fn interactive() -> Self {
        Permissions {
            interactive: true,
            edits_allowed: false,
            shell_allowed: false,
            shell_commands: HashSet::new(),
        }
    }

    pub fn one_shot(allow_edits: bool, allow_shell: bool) -> Self {
        Permissions {
            interactive: false,
            edits_allowed: allow_edits,
            shell_allowed: allow_shell,
            shell_commands: HashSet::new(),
        }
    }

    pub fn verdict(&self, action: &Action) -> Verdict {
        let allowed = match action {
            Action::Edit => self.edits_allowed,
            Action::Shell(cmd) => self.shell_allowed || self.shell_commands.contains(cmd),
        };
        match (allowed, self.interactive) {
            (true, _) => Verdict::Allow,
            (false, true) => Verdict::Ask,
            (false, false) => Verdict::Deny,
        }
    }

    pub fn grant_session(&mut self, action: &Action) {
        match action {
            Action::Edit => self.edits_allowed = true,
            Action::Shell(cmd) => {
                self.shell_commands.insert(cmd.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(c: &str) -> Action {
        Action::Shell(c.to_string())
    }

    #[test]
    fn interactive_asks_then_remembers_edits_globally() {
        let mut p = Permissions::interactive();
        assert_eq!(p.verdict(&Action::Edit), Verdict::Ask);
        p.grant_session(&Action::Edit);
        assert_eq!(p.verdict(&Action::Edit), Verdict::Allow);
        assert_eq!(p.verdict(&sh("ls")), Verdict::Ask);
    }

    #[test]
    fn shell_grant_is_scoped_to_exact_command() {
        let mut p = Permissions::interactive();
        p.grant_session(&sh("cargo test"));
        assert_eq!(p.verdict(&sh("cargo test")), Verdict::Allow);
        assert_eq!(p.verdict(&sh("cargo test ")), Verdict::Ask);
        assert_eq!(p.verdict(&sh("rm -rf x")), Verdict::Ask);
        assert_eq!(p.verdict(&Action::Edit), Verdict::Ask);
    }

    #[test]
    fn one_shot_denies_without_flags() {
        let p = Permissions::one_shot(false, false);
        assert_eq!(p.verdict(&Action::Edit), Verdict::Deny);
        assert_eq!(p.verdict(&sh("ls")), Verdict::Deny);
    }

    #[test]
    fn one_shot_flags_are_independent() {
        let p = Permissions::one_shot(true, false);
        assert_eq!(p.verdict(&Action::Edit), Verdict::Allow);
        assert_eq!(p.verdict(&sh("ls")), Verdict::Deny);
        let p = Permissions::one_shot(false, true);
        assert_eq!(p.verdict(&Action::Edit), Verdict::Deny);
        assert_eq!(p.verdict(&sh("ls")), Verdict::Allow);
    }
}
