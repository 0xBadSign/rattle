# args

A command-line argument parser in plain Rust, with no `unsafe` and no other crate: flags, options with values, grouped short flags, positionals, `--`, subcommands, required and repeated arguments, a `--help` text, and errors that name the bad argument. It is not proved.

| Item | What | Notes |
|---|---|---|
| `Command` | A program or a subcommand | `about`, `arg` and `subcommand` build it; `parse` reads a command line; `help` is its help text |
| `Arg` | One argument | `flag`, `option` or `positional`; then `short`, `help`, `value_name`, `required`, `repeated` |
| `Matches` | What was found | `flag`, `count`, `value`, `values`, `subcommand`, by the argument's name |
| `Error` | Why there are no `Matches` | `Display` gives a message that names the argument, or the help text |

## Use

```rust
use args::{Arg, Command, Error};

let command = Command::new("copy")
    .about("Copies files.")
    .arg(Arg::flag("verbose").short('v').help("Say more"))
    .arg(Arg::option("out").short('o').value_name("FILE").required())
    .arg(Arg::positional("input").required().repeated());

let words: Vec<String> = std::env::args().skip(1).collect();
match command.parse(&words) {
    Ok(found) => {
        let out = found.value("out");
        let inputs = found.values("input");
        // ...
    }
    Err(Error::Help(text)) => print!("{text}"),
    Err(error) => {
        eprintln!("error: {error}");
        std::process::exit(2);
    }
}
```

## What a command line means

| Written | Read as |
|---|---|
| `--verbose`, `-v` | A flag |
| `-vf` | The flags `v` and `f` |
| `--out a`, `--out=a`, `-o a`, `-oa`, `-o=a` | An option with the value `a` |
| `-voa` | The flag `v`, then the option `o` with the value `a` |
| `--` | Every word after it is positional |
| `-` | A value, often meant as standard input |
| A subcommand's name | All words after it belong to that subcommand |
| `--help`, `-h` | The help text, as `Error::Help`. An argument may take `-h`; `--help` stays |

- **A value in a word of its own cannot start with `-`** (only `-` alone can), so `--out -v` is an error and not a file named `-v`. Write `--out=-5` or `-o-5`. A positional that starts with `-`, such as `-5`, goes after `--`.
- **A subcommand's name wins over a positional** with the same text, unless it is after `--`. What is required of the parent must be given before the name.
- **A flag may be given many times**, and `count` says how often. An option may only if it is `repeated`.
- **A repeated positional must be the last one**, and a required positional cannot follow an optional one.
- **A mistake in the description**, such as two arguments with one name, or one named `help`, is `Error::Definition` from `parse`.
- **A name that the command does not have** gives nothing from `Matches`, the same as an argument that was not given. A typo in a name is not reported.

## What it does not do

- **Other types.** Every value is text; the caller turns it into a number or a path.
- **Words that are not UTF-8.** `parse` takes text, and `std::env::args` panics on such a word.
- **Short-only options, default values, values from the environment, shell completion.** Every flag and option has a long name.

## Tests

`stack/test.sh args`. They check flags alone and grouped, every form of an option, values that start with `-`, positionals and `--`, subcommands two levels deep, required and repeated arguments, each error and its message, escaped control characters, the help text in full, and each mistake in a description. `stack/controls.py` has no planted bugs for this crate yet.
