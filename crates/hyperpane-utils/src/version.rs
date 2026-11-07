use std::{fmt, num::ParseIntError, str::FromStr};

/// A version of dot-separated numbers, such as `27.1`, compared number by
/// number; a version that is a prefix of a longer one is older.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(Vec<u32>);

impl Version {
    pub fn numbers(&self) -> &[u32] {
        &self.0
    }
}

impl FromStr for Version {
    type Err = ParseIntError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.split('.')
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let numbers: Vec<_> = self.0.iter().map(u32::to_string).collect();
        formatter.write_str(&numbers.join("."))
    }
}

/// `description` ends with a dotted version, such as `Xcode 27.1`.
pub fn at_least(description: &str, minimum: &[u32]) -> Result<String, String> {
    let minimum = Version(minimum.to_vec());
    let version = description
        .split_whitespace()
        .last()
        .map(str::parse::<Version>);
    match version {
        Some(Ok(version)) if version >= minimum => Ok(description.to_owned()),
        Some(Ok(_)) => Err(format!("{description} is older than {minimum}")),
        Some(Err(_)) | None => Err(format!("cannot read a version from {description:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{Version, at_least};

    #[test]
    fn versions_compare_number_by_number() {
        for (description, minimum, expected) in [
            ("Xcode 27.1", &[27][..], Ok("Xcode 27.1")),
            ("Xcode 26.4", &[27], Err("Xcode 26.4 is older than 27")),
            ("fusor 0.1.10", &[0, 1, 2], Ok("fusor 0.1.10")),
            (
                "fusor 0.1.1",
                &[0, 1, 2],
                Err("fusor 0.1.1 is older than 0.1.2"),
            ),
            ("", &[0, 1, 2], Err("cannot read a version from \"\"")),
        ] {
            let expected = expected.map(str::to_owned).map_err(str::to_owned);
            assert_eq!(at_least(description, minimum), expected, "{description}");
        }
        let mut runtimes: Vec<Version> = ["27", "26.4", "27.1"]
            .into_iter()
            .map(|text| text.parse().unwrap())
            .collect();
        runtimes.sort_by(|newer, older| older.cmp(newer));
        let shown: Vec<_> = runtimes.iter().map(Version::to_string).collect();
        assert_eq!(shown, ["27.1", "27", "26.4"]);
    }
}
