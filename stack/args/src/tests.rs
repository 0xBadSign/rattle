//! Command lines against what they should give: flags and groups, the forms
//! of an option, positionals and `--`, subcommands, required and repeated
//! arguments, the help text, every error and every mistake in a description.

use super::{Arg, Command, Error, Matches};

fn tool() -> Command {
    Command::new("tool")
        .about("Copies things.")
        .arg(Arg::flag("verbose").short('v').help("Say more"))
        .arg(Arg::flag("force").short('f'))
        .arg(Arg::option("out").short('o').value_name("FILE").help("Where to write"))
        .arg(Arg::option("include").short('I').repeated().help("A folder to search"))
        .arg(Arg::positional("input").required().help("What to read"))
        .arg(Arg::positional("extra").repeated())
}

fn git() -> Command {
    let commit = Command::new("commit")
        .about("Record changes")
        .arg(Arg::option("message").short('m').required().help("The message"));
    let remote = Command::new("remote").subcommand(Command::new("add").arg(Arg::positional("url").required()));
    Command::new("git").arg(Arg::flag("quiet").short('q')).subcommand(commit).subcommand(remote)
}

fn read(command: &Command, words: &[&str]) -> Matches {
    command.parse(words).unwrap()
}

fn refuse(command: &Command, words: &[&str]) -> Error {
    command.parse(words).unwrap_err()
}

#[test]
fn flags_are_read_alone_and_in_groups() {
    let m = read(&tool(), &["--verbose", "in"]);
    assert!(m.flag("verbose"));
    assert!(!m.flag("force"));
    assert!(!m.flag("no-such-name"));
    assert_eq!(m.value("verbose"), None);
    let m = read(&tool(), &["-vfv", "--verbose", "in"]);
    assert_eq!(m.count("verbose"), 3);
    assert_eq!(m.count("force"), 1);
    assert_eq!(m.count("out"), 0);
}

#[test]
fn every_form_of_an_option_gives_its_value() {
    for words in [
        &["--out", "a", "in"][..],
        &["--out=a", "in"],
        &["-o", "a", "in"],
        &["-oa", "in"],
        &["-o=a", "in"],
        &["-vfoa", "in"],
        &["-vfo", "a", "in"],
        &["in", "--out", "a"],
    ] {
        let m = read(&tool(), words);
        assert_eq!(m.value("out"), Some("a"), "{words:?}");
        assert_eq!(m.value("input"), Some("in"), "{words:?}");
    }
    assert_eq!(read(&tool(), &["--out=a=b", "in"]).value("out"), Some("a=b"));
    assert_eq!(read(&tool(), &["--out=", "in"]).value("out"), Some(""));
    assert_eq!(read(&tool(), &["-o==", "in"]).value("out"), Some("="));
    assert_eq!(read(&tool(), &["-oé", "in"]).value("out"), Some("é"));
}

#[test]
fn a_value_that_starts_with_a_dash_must_be_attached() {
    assert_eq!(refuse(&tool(), &["--out"]), Error::MissingValue("--out".to_string()));
    assert_eq!(refuse(&tool(), &["-o"]), Error::MissingValue("-o".to_string()));
    assert_eq!(refuse(&tool(), &["--out", "-v", "in"]), Error::MissingValue("--out".to_string()));
    assert_eq!(refuse(&tool(), &["-o", "--", "in"]), Error::MissingValue("-o".to_string()));
    assert_eq!(read(&tool(), &["--out=-5", "in"]).value("out"), Some("-5"));
    assert_eq!(read(&tool(), &["-o-5", "in"]).value("out"), Some("-5"));
    assert_eq!(read(&tool(), &["-o", "-", "in"]).value("out"), Some("-"));
}

#[test]
fn positionals_fill_in_order_and_the_repeated_one_takes_the_rest() {
    let m = read(&tool(), &["a", "b", "-", "d"]);
    assert_eq!(m.value("input"), Some("a"));
    assert_eq!(m.values("extra"), ["b", "-", "d"]);
    assert_eq!(m.value("extra"), Some("b"));
    assert_eq!(m.count("extra"), 3);
    assert!(read(&tool(), &["a"]).values("extra").is_empty());
}

#[test]
fn after_two_dashes_every_word_is_positional() {
    let m = read(&tool(), &["--", "-v", "--out", "--", "--help"]);
    assert_eq!(m.value("input"), Some("-v"));
    assert_eq!(m.values("extra"), ["--out", "--", "--help"]);
    assert!(!m.flag("verbose"));
    let error = refuse(&git(), &["--", "commit"]);
    assert_eq!(error, Error::UnexpectedArgument("commit".to_string()));
}

#[test]
fn a_subcommand_takes_the_words_after_it() {
    let m = read(&git(), &["-q", "commit", "-m", "first"]);
    assert!(m.flag("quiet"));
    let (name, inner) = m.subcommand().unwrap();
    assert_eq!(name, "commit");
    assert_eq!(inner.value("message"), Some("first"));
    assert!(inner.subcommand().is_none());

    let m = read(&git(), &["remote", "add", "here"]);
    let (name, remote) = m.subcommand().unwrap();
    assert_eq!(name, "remote");
    let (name, add) = remote.subcommand().unwrap();
    assert_eq!(name, "add");
    assert_eq!(add.value("url"), Some("here"));

    assert!(read(&git(), &[]).subcommand().is_none());
    assert_eq!(refuse(&git(), &["push"]), Error::UnknownSubcommand("push".to_string()));
    assert_eq!(refuse(&git(), &["commit", "-q"]), Error::UnknownOption("-q".to_string()));
}

#[test]
fn a_required_argument_must_be_there() {
    assert_eq!(refuse(&tool(), &[]), Error::Required("<INPUT>".to_string()));
    assert_eq!(refuse(&git(), &["commit"]), Error::Required("--message".to_string()));
    let command = Command::new("c").arg(Arg::flag("yes").required()).subcommand(Command::new("go"));
    assert_eq!(refuse(&command, &["go"]), Error::Required("--yes".to_string()));
    assert!(read(&command, &["--yes", "go"]).flag("yes"));
}

#[test]
fn only_a_repeated_option_takes_two_values() {
    let m = read(&tool(), &["-Ia", "--include", "b", "--include=c", "in"]);
    assert_eq!(m.values("include"), ["a", "b", "c"]);
    assert_eq!(m.count("include"), 3);
    assert_eq!(refuse(&tool(), &["-oa", "--out", "b", "in"]), Error::Repeated("--out".to_string()));
    assert_eq!(refuse(&tool(), &["--out=a", "-ob", "in"]), Error::Repeated("-o".to_string()));
}

#[test]
fn a_word_that_fits_nothing_is_named() {
    assert_eq!(refuse(&tool(), &["--nope=1"]), Error::UnknownOption("--nope".to_string()));
    assert_eq!(refuse(&tool(), &["--input", "a"]), Error::UnknownOption("--input".to_string()));
    assert_eq!(refuse(&tool(), &["-vx"]), Error::UnknownOption("-x".to_string()));
    assert_eq!(refuse(&tool(), &["--=a"]), Error::UnknownOption("--".to_string()));
    assert_eq!(refuse(&tool(), &["--verbose=1"]), Error::UnexpectedValue("--verbose".to_string()));
    assert_eq!(refuse(&tool(), &["-v=1"]), Error::UnexpectedValue("-v".to_string()));
    assert_eq!(refuse(&tool(), &["--help=1"]), Error::UnexpectedValue("--help".to_string()));
    let command = Command::new("c");
    assert_eq!(refuse(&command, &["a"]), Error::UnexpectedArgument("a".to_string()));
}

#[test]
fn owned_strings_are_read_too() {
    let words = vec!["-v".to_string(), "in".to_string()];
    assert!(tool().parse(&words).unwrap().flag("verbose"));
}

#[test]
fn the_help_text_lists_arguments_options_and_commands() {
    let text = "Copies things.\n\
        \n\
        Usage: tool [OPTIONS] <INPUT> [EXTRA]...\n\
        \n\
        Arguments:\n\
        \x20 <INPUT>     What to read (required)\n\
        \x20 [EXTRA]...  (repeatable)\n\
        \n\
        Options:\n\
        \x20 -v, --verbose            Say more\n\
        \x20 -f, --force\n\
        \x20 -o, --out <FILE>         Where to write\n\
        \x20 -I, --include <INCLUDE>  A folder to search (repeatable)\n\
        \x20 -h, --help               Print this help\n";
    assert_eq!(tool().help(), text);
    let text = "Usage: git [OPTIONS] [COMMAND]\n\
        \n\
        Options:\n\
        \x20 -q, --quiet\n\
        \x20 -h, --help   Print this help\n\
        \n\
        Commands:\n\
        \x20 commit  Record changes\n\
        \x20 remote\n";
    assert_eq!(git().help(), text);
}

#[test]
fn help_is_that_of_the_command_reached() {
    assert_eq!(refuse(&tool(), &["--help"]), Error::Help(tool().help()));
    assert_eq!(refuse(&tool(), &["-vh"]), Error::Help(tool().help()));
    let text = "Record changes\n\
        \n\
        Usage: git commit --message <MESSAGE> [OPTIONS]\n\
        \n\
        Options:\n\
        \x20 -m, --message <MESSAGE>  The message (required)\n\
        \x20 -h, --help               Print this help\n";
    assert_eq!(refuse(&git(), &["commit", "--help"]), Error::Help(text.to_string()));
}

#[test]
fn an_argument_may_take_the_letter_h() {
    let command = Command::new("c").arg(Arg::option("host").short('h'));
    assert_eq!(read(&command, &["-h", "here"]).value("host"), Some("here"));
    assert!(command.help().contains("\n      --help"));
    assert_eq!(refuse(&command, &["--help"]), Error::Help(command.help()));
}

#[test]
fn every_error_names_the_argument_and_escapes_it() {
    let name = || "x".to_string();
    for (error, text) in [
        (Error::UnknownOption(name()), "unknown option \"x\""),
        (Error::MissingValue(name()), "option \"x\" needs a value"),
        (Error::UnexpectedValue(name()), "\"x\" takes no value"),
        (Error::Repeated(name()), "option \"x\" was given more than once"),
        (Error::Required(name()), "\"x\" is required"),
        (Error::UnexpectedArgument(name()), "unexpected argument \"x\""),
        (Error::UnknownSubcommand(name()), "unknown subcommand \"x\""),
        (Error::Definition(name()), "the command is described wrongly: x"),
        (Error::Help(name()), "x"),
    ] {
        assert_eq!(error.to_string(), text);
    }
    let error = refuse(&tool(), &["--\x1b[2J"]);
    assert_eq!(error.to_string(), "unknown option \"--\\u{1b}[2J\"");
}

#[test]
fn a_wrong_description_is_an_error() {
    let c = || Command::new("c");
    let wrong = [
        c().arg(Arg::flag("")),
        c().arg(Arg::flag("-a")),
        c().arg(Arg::option("a=b")),
        c().arg(Arg::flag("help")),
        c().arg(Arg::flag("a")).arg(Arg::option("a")),
        c().arg(Arg::flag("a").short('-')),
        c().arg(Arg::flag("a").short('=')),
        c().arg(Arg::flag("a").short(' ')),
        c().arg(Arg::flag("a").short('\x07')),
        c().arg(Arg::positional("a").short('a')),
        c().arg(Arg::flag("a").short('x')).arg(Arg::flag("b").short('x')),
        c().arg(Arg::positional("a").repeated()).arg(Arg::positional("b")),
        c().arg(Arg::positional("a")).arg(Arg::positional("b").required()),
        c().subcommand(Command::new("")),
        c().subcommand(Command::new("-s")),
        c().subcommand(Command::new("s")).subcommand(Command::new("s")),
        c().subcommand(Command::new("s").arg(Arg::flag("help"))),
    ];
    for command in wrong {
        let error = refuse(&command, &[]);
        assert!(matches!(error, Error::Definition(_)), "{command:?} gave {error:?}");
    }
}
