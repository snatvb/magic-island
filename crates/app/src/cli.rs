use std::time::Duration;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub exit_after: Option<Duration>,
}

pub fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--exit-after" => {
                let seconds = arguments
                    .next()
                    .ok_or("--exit-after needs a number of seconds")?;
                let seconds: u64 = seconds
                    .parse()
                    .map_err(|_| format!("--exit-after: not a number of seconds: {seconds}"))?;
                options.exit_after = Some(Duration::from_secs(seconds));
            }
            unknown => {
                return Err(format!("unknown argument: {unknown}"));
            }
        }
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(arguments: &[&str]) -> Result<Options, String> {
        parse(arguments.iter().map(|argument| argument.to_string()))
    }

    #[test]
    fn no_arguments_run_forever() {
        assert_eq!(parse_strs(&[]), Ok(Options::default()));
    }

    #[test]
    fn exit_after_takes_seconds() {
        let options = parse_strs(&["--exit-after", "5"]).unwrap();
        assert_eq!(options.exit_after, Some(Duration::from_secs(5)));
    }

    #[test]
    fn exit_after_without_value_fails() {
        assert!(parse_strs(&["--exit-after"]).is_err());
    }

    #[test]
    fn unknown_argument_fails() {
        assert!(parse_strs(&["--expanded"]).is_err());
    }
}
