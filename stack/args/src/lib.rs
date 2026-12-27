//! `args`: a command-line argument parser in plain Rust.
//!
//! Owns: `Command`, which describes a program or a subcommand, `Arg`, one
//! flag, option or positional argument of it, `Matches`, what was found on a
//! command line, `Error`, why a command line was refused, and the `--help`
//! text.
//! Never absorbs: reading the process's arguments (the caller passes them,
//! without the program name), printing and exiting (help comes back as
//! `Error::Help`), and turning a value into a number or a path. No `unsafe`
//! and no other crate.
//!
//! The properties it keeps, tested in `tests.rs`:
//!
//! - A flag is `--name` or its short letter. Short flags may be grouped:
//!   `-vf`. `count` says how often a flag was given.
//! - An option takes one value: `--name value`, `--name=value`, `-n value`,
//!   `-nvalue` or `-n=value`. It may end a group: `-vnvalue`.
//! - A value in a word of its own cannot start with `-`, apart from `-`
//!   alone, so a forgotten value never swallows the next option. Write
//!   `--name=-5` or `-n-5`.
//! - Other words fill the positional arguments in the order they were added.
//!   After `--` every word is positional.
//! - A word that names a subcommand, before `--`, hands all words after it to
//!   that subcommand.
//! - A required argument that is missing, and a second value for an argument
//!   that is not repeated, are errors.
//! - `--help`, and `-h` unless an argument uses that letter, give the help
//!   text of the command that was reached.
//! - An error names the argument. Text from the command line is quoted and
//!   its control characters are escaped.
//! - A mistake in the description of a command, such as two arguments with
//!   one name, is `Error::Definition` from `parse`, not a panic.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Flag,
    Option,
    Positional,
}

/// One argument of a command. Its name is what `Matches` is asked for, and
/// for a flag or an option it is also the long form, `--name`.
#[derive(Clone, Debug)]
pub struct Arg {
    kind: Kind,
    name: String,
    short: Option<char>,
    help: String,
    value_name: String,
    required: bool,
    repeated: bool,
}

impl Arg {
    fn new(kind: Kind, name: &str) -> Arg {
        Arg {
            kind,
            name: name.to_string(),
            short: None,
            help: String::new(),
            value_name: name.to_uppercase(),
            required: false,
            repeated: false,
        }
    }

    /// `--name`, with no value.
    pub fn flag(name: &str) -> Arg {
        Arg::new(Kind::Flag, name)
    }

    /// `--name VALUE`.
    pub fn option(name: &str) -> Arg {
        Arg::new(Kind::Option, name)
    }

    /// A value known by its place on the command line.
    pub fn positional(name: &str) -> Arg {
        Arg::new(Kind::Positional, name)
    }

    /// Also `-c`, for a flag or an option.
    pub fn short(mut self, c: char) -> Arg {
        self.short = Some(c);
        self
    }

    /// The line about it in the help text.
    pub fn help(mut self, text: &str) -> Arg {
        self.help = text.to_string();
        self
    }

    /// What the help text calls the value. The default is the name in upper
    /// case.
    pub fn value_name(mut self, name: &str) -> Arg {
        self.value_name = name.to_string();
        self
    }

    /// The command line must have it.
    pub fn required(mut self) -> Arg {
        self.required = true;
        self
    }

    /// An option may be given many times. A positional takes all the words
    /// that are left, so it must be the last positional. A flag may always be
    /// given many times.
    pub fn repeated(mut self) -> Arg {
        self.repeated = true;
        self
    }

    /// How errors name it.
    fn shown(&self) -> String {
        match self.kind {
            Kind::Positional => format!("<{}>", self.value_name),
            Kind::Flag | Kind::Option => format!("--{}", self.name),
        }
    }

    /// The left column of its line in the help text.
    fn left(&self) -> String {
        if self.kind == Kind::Positional {
            let dots = if self.repeated { "..." } else { "" };
            return if self.required {
                format!("<{}>{dots}", self.value_name)
            } else {
                format!("[{}]{dots}", self.value_name)
            };
        }
        let mut text = match self.short {
            Some(c) => format!("-{c}, --{}", self.name),
            None => format!("    --{}", self.name),
        };
        if self.kind == Kind::Option {
            text.push_str(&format!(" <{}>", self.value_name));
        }
        text
    }

    /// The right column of its line in the help text.
    fn right(&self) -> String {
        let mut parts = Vec::new();
        if !self.help.is_empty() {
            parts.push(self.help.as_str());
        }
        if self.required {
            parts.push("(required)");
        }
        if self.repeated && self.kind != Kind::Flag {
            parts.push("(repeatable)");
        }
        parts.join(" ")
    }
}

/// A program or a subcommand, with its arguments and subcommands.
#[derive(Clone, Debug)]
pub struct Command {
    name: String,
    about: String,
    args: Vec<Arg>,
    subcommands: Vec<Command>,
}

impl Command {
    pub fn new(name: &str) -> Command {
        Command { name: name.to_string(), about: String::new(), args: Vec::new(), subcommands: Vec::new() }
    }

    /// What it does, for the help text.
    pub fn about(mut self, text: &str) -> Command {
        self.about = text.to_string();
        self
    }

    pub fn arg(mut self, arg: Arg) -> Command {
        self.args.push(arg);
        self
    }

    pub fn subcommand(mut self, command: Command) -> Command {
        self.subcommands.push(command);
        self
    }

    /// Reads a command line. `args` are the words after the program name, as
    /// from `std::env::args().skip(1)`.
    pub fn parse<S: AsRef<str>>(&self, args: &[S]) -> Result<Matches, Error> {
        self.check()?;
        let mut words: Vec<&str> = Vec::new();
        for arg in args {
            words.push(arg.as_ref());
        }
        self.read(&self.name, &words)
    }

    /// The help text of this command. The text of a subcommand comes from
    /// `parse`, as `Error::Help`.
    pub fn help(&self) -> String {
        self.render(&self.name)
    }

    /// Refuses a description that could not be read one way only.
    fn check(&self) -> Result<(), Error> {
        let mut optional_positional = false;
        let mut repeated_positional = false;
        for (i, arg) in self.args.iter().enumerate() {
            let before = &self.args[..i];
            if arg.name.is_empty() || arg.name.starts_with('-') || arg.name.contains('=') || arg.name == "help" {
                return Err(Error::Definition(format!("bad argument name {:?}", arg.name)));
            }
            if before.iter().any(|other| other.name == arg.name) {
                return Err(Error::Definition(format!("two arguments are named {:?}", arg.name)));
            }
            if let Some(c) = arg.short {
                if arg.kind == Kind::Positional || c == '-' || c == '=' || c.is_whitespace() || c.is_control() {
                    return Err(Error::Definition(format!("bad short name {c:?} for {:?}", arg.name)));
                }
                if before.iter().any(|other| other.short == Some(c)) {
                    return Err(Error::Definition(format!("two arguments have the short name {c:?}")));
                }
            }
            if arg.kind == Kind::Positional {
                if repeated_positional {
                    return Err(Error::Definition(format!("{:?} comes after a repeated positional", arg.name)));
                }
                if arg.required && optional_positional {
                    let text = format!("required {:?} comes after an optional positional", arg.name);
                    return Err(Error::Definition(text));
                }
                optional_positional = optional_positional || !arg.required;
                repeated_positional = arg.repeated;
            }
        }
        for (i, sub) in self.subcommands.iter().enumerate() {
            if sub.name.is_empty() || sub.name.starts_with('-') {
                return Err(Error::Definition(format!("bad subcommand name {:?}", sub.name)));
            }
            if self.subcommands[..i].iter().any(|other| other.name == sub.name) {
                return Err(Error::Definition(format!("two subcommands are named {:?}", sub.name)));
            }
            sub.check()?;
        }
        Ok(())
    }

    /// `path` is the names of the commands that led here, for the help text.
    fn read(&self, path: &str, words: &[&str]) -> Result<Matches, Error> {
        let positionals: Vec<&Arg> = self.args.iter().filter(|arg| arg.kind == Kind::Positional).collect();
        let mut matches = Matches::default();
        let mut next_positional = 0;
        let mut options_ended = false;
        let mut at = 0;
        while at < words.len() {
            let word = words[at];
            at += 1;
            if !options_ended {
                if word == "--" {
                    options_ended = true;
                    continue;
                }
                if word.starts_with("--") {
                    self.read_long(path, word, words, &mut at, &mut matches)?;
                    continue;
                }
                if word.len() > 1 && word.starts_with('-') {
                    self.read_short(path, word, words, &mut at, &mut matches)?;
                    continue;
                }
                if let Some(sub) = self.subcommands.iter().find(|sub| sub.name == word) {
                    let inner = sub.read(&format!("{path} {}", sub.name), &words[at..])?;
                    matches.sub = Some(Box::new((sub.name.clone(), inner)));
                    break;
                }
            }
            if next_positional < positionals.len() {
                let arg = positionals[next_positional];
                matches.add(&arg.name, Some(word));
                if !arg.repeated {
                    next_positional += 1;
                }
            } else if !options_ended && !self.subcommands.is_empty() {
                return Err(Error::UnknownSubcommand(word.to_string()));
            } else {
                return Err(Error::UnexpectedArgument(word.to_string()));
            }
        }
        for arg in &self.args {
            if arg.required && matches.count(&arg.name) == 0 {
                return Err(Error::Required(arg.shown()));
            }
        }
        Ok(matches)
    }

    /// A word that starts with `--` and is longer than that. `at` is the word
    /// after it.
    fn read_long(
        &self,
        path: &str,
        word: &str,
        words: &[&str],
        at: &mut usize,
        matches: &mut Matches,
    ) -> Result<(), Error> {
        let (shown, attached) = match word.split_once('=') {
            Some((shown, value)) => (shown, Some(value)),
            None => (word, None),
        };
        if shown == "--help" {
            return Err(match attached {
                Some(_) => Error::UnexpectedValue(shown.to_string()),
                None => Error::Help(self.render(path)),
            });
        }
        let name = &shown[2..];
        let found = self.args.iter().find(|arg| arg.kind != Kind::Positional && arg.name == name);
        let Some(arg) = found else {
            return Err(Error::UnknownOption(shown.to_string()));
        };
        if arg.kind == Kind::Flag {
            if attached.is_some() {
                return Err(Error::UnexpectedValue(shown.to_string()));
            }
            matches.add(&arg.name, None);
            return Ok(());
        }
        let value = match attached {
            Some(value) => value,
            None => following(words, at, shown)?,
        };
        matches.set(arg, shown, value)
    }

    /// A word that starts with one `-`: flags, and at most one option, whose
    /// value is the rest of the word or else the next word.
    fn read_short(
        &self,
        path: &str,
        word: &str,
        words: &[&str],
        at: &mut usize,
        matches: &mut Matches,
    ) -> Result<(), Error> {
        let group = &word[1..];
        for (i, c) in group.char_indices() {
            let shown = format!("-{c}");
            let Some(arg) = self.args.iter().find(|arg| arg.short == Some(c)) else {
                return Err(if c == 'h' { Error::Help(self.render(path)) } else { Error::UnknownOption(shown) });
            };
            let rest = &group[i + c.len_utf8()..];
            if arg.kind == Kind::Option {
                let value = if rest.is_empty() {
                    following(words, at, &shown)?
                } else {
                    rest.strip_prefix('=').unwrap_or(rest)
                };
                return matches.set(arg, &shown, value);
            }
            if rest.starts_with('=') {
                return Err(Error::UnexpectedValue(shown));
            }
            matches.add(&arg.name, None);
        }
        Ok(())
    }

    fn render(&self, path: &str) -> String {
        let mut text = String::new();
        if !self.about.is_empty() {
            text.push_str(&self.about);
            text.push_str("\n\n");
        }
        text.push_str("Usage: ");
        text.push_str(path);
        for arg in &self.args {
            if arg.required && arg.kind != Kind::Positional {
                text.push(' ');
                text.push_str(&arg.shown());
                if arg.kind == Kind::Option {
                    text.push_str(&format!(" <{}>", arg.value_name));
                }
            }
        }
        text.push_str(" [OPTIONS]");
        let mut positionals = Vec::new();
        let mut options = Vec::new();
        for arg in &self.args {
            if arg.kind == Kind::Positional {
                text.push(' ');
                text.push_str(&arg.left());
                positionals.push((arg.left(), arg.right()));
            } else {
                options.push((arg.left(), arg.right()));
            }
        }
        if !self.subcommands.is_empty() {
            text.push_str(" [COMMAND]");
        }
        text.push('\n');
        let short_taken = self.args.iter().any(|arg| arg.short == Some('h'));
        let help = if short_taken { "    --help" } else { "-h, --help" };
        options.push((help.to_string(), "Print this help".to_string()));
        let mut commands = Vec::new();
        for sub in &self.subcommands {
            commands.push((sub.name.clone(), sub.about.clone()));
        }
        section(&mut text, "Arguments", &positionals);
        section(&mut text, "Options", &options);
        section(&mut text, "Commands", &commands);
        text
    }
}

/// The value of an option when it is a word of its own.
fn following<'a>(words: &[&'a str], at: &mut usize, shown: &str) -> Result<&'a str, Error> {
    match words.get(*at) {
        Some(&next) if next == "-" || !next.starts_with('-') => {
            *at += 1;
            Ok(next)
        }
        _ => Err(Error::MissingValue(shown.to_string())),
    }
}

/// One titled list of the help text, in two columns. Nothing if it is empty.
fn section(text: &mut String, title: &str, rows: &[(String, String)]) {
    if rows.is_empty() {
        return;
    }
    let mut width: usize = 0;
    for (left, _) in rows {
        width = width.max(left.chars().count());
    }
    text.push('\n');
    text.push_str(title);
    text.push_str(":\n");
    for (left, right) in rows {
        text.push_str("  ");
        text.push_str(left);
        if !right.is_empty() {
            for _ in left.chars().count()..width + 2 {
                text.push(' ');
            }
            text.push_str(right);
        }
        text.push('\n');
    }
}

#[derive(Clone, Debug)]
struct Found {
    name: String,
    count: usize,
    values: Vec<String>,
}

/// What a command line held. Arguments are asked for by name; a name that the
/// command does not have is the same as one that was not given.
#[derive(Clone, Debug, Default)]
pub struct Matches {
    found: Vec<Found>,
    sub: Option<Box<(String, Matches)>>,
}

impl Matches {
    /// Whether the argument was given.
    pub fn flag(&self, name: &str) -> bool {
        self.count(name) > 0
    }

    /// How often the argument was given.
    pub fn count(&self, name: &str) -> usize {
        match self.find(name) {
            Some(found) => found.count,
            None => 0,
        }
    }

    /// The first value of an option or a positional.
    pub fn value(&self, name: &str) -> Option<&str> {
        match self.find(name) {
            Some(found) => found.values.first().map(|value| value.as_str()),
            None => None,
        }
    }

    /// Every value, in the order of the command line.
    pub fn values(&self, name: &str) -> Vec<&str> {
        let mut values = Vec::new();
        if let Some(found) = self.find(name) {
            for value in &found.values {
                values.push(value.as_str());
            }
        }
        values
    }

    /// The subcommand that was named, and what it was given.
    pub fn subcommand(&self) -> Option<(&str, &Matches)> {
        match &self.sub {
            Some(sub) => Some((sub.0.as_str(), &sub.1)),
            None => None,
        }
    }

    fn find(&self, name: &str) -> Option<&Found> {
        self.found.iter().find(|found| found.name == name)
    }

    /// One more occurrence of the argument, with its value if it has one.
    fn add(&mut self, name: &str, value: Option<&str>) {
        let values: Vec<String> = value.into_iter().map(|value| value.to_string()).collect();
        match self.found.iter_mut().find(|found| found.name == name) {
            Some(found) => {
                found.count += 1;
                found.values.extend(values);
            }
            None => self.found.push(Found { name: name.to_string(), count: 1, values }),
        }
    }

    /// Adds the value of an option.
    fn set(&mut self, arg: &Arg, shown: &str, value: &str) -> Result<(), Error> {
        if !arg.repeated && self.count(&arg.name) > 0 {
            return Err(Error::Repeated(shown.to_string()));
        }
        self.add(&arg.name, Some(value));
        Ok(())
    }
}

/// Why `parse` gave no `Matches`. The text in each case but the last two is
/// the argument: as it was written, or for `Required` as `--name` or
/// `<VALUE>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The command has no such flag or option.
    UnknownOption(String),
    /// An option came with no value.
    MissingValue(String),
    /// A flag came with a value.
    UnexpectedValue(String),
    /// An option that is not repeated was given twice.
    Repeated(String),
    /// A required argument is not there.
    Required(String),
    /// A word with no positional argument left to take it.
    UnexpectedArgument(String),
    /// A word that names none of the subcommands.
    UnknownSubcommand(String),
    /// The command itself is described wrongly: a mistake in the program.
    Definition(String),
    /// Help was asked for. This is the text to print; it is not a failure.
    Help(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::UnknownOption(name) => write!(f, "unknown option {name:?}"),
            Error::MissingValue(name) => write!(f, "option {name:?} needs a value"),
            Error::UnexpectedValue(name) => write!(f, "{name:?} takes no value"),
            Error::Repeated(name) => write!(f, "option {name:?} was given more than once"),
            Error::Required(name) => write!(f, "{name:?} is required"),
            Error::UnexpectedArgument(word) => write!(f, "unexpected argument {word:?}"),
            Error::UnknownSubcommand(word) => write!(f, "unknown subcommand {word:?}"),
            Error::Definition(what) => write!(f, "the command is described wrongly: {what}"),
            Error::Help(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests;
