//! The open source projects that the lab offers, from `projects.txt`.

/// The list, which `fetch.py` reads too.
const LIST: &str = include_str!("../projects.txt");

/// A design of our own, for the format that no open source project was found for.
const BLINKER: &[u8] = include_bytes!("../../tests/samples/pads-logic/blinker.txt");

/// A project with some of its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// The program that it was made with.
    pub format: &'static str,
    /// What the list calls it.
    pub name: &'static str,
    /// The license of the design.
    pub license: &'static str,
    /// Owner and name on GitHub. Empty for the design that is part of the lab.
    pub repository: &'static str,
    /// The commit that the files are from.
    pub commit: &'static str,
    /// The paths of the files in the repository.
    pub files: Vec<&'static str>,
}

impl Project {
    /// The page of the project at that commit.
    pub fn page(&self) -> String {
        format!(
            "https://github.com/{}/tree/{}",
            self.repository, self.commit
        )
    }

    /// Where `fetch.py` puts a file, below its folder.
    pub fn local(&self, file: &str) -> String {
        format!("{}/{file}", self.repository)
    }

    /// The content of the design that is part of the lab.
    pub fn built_in(&self) -> Option<&'static [u8]> {
        self.repository.is_empty().then_some(BLINKER)
    }
}

/// All projects, those of one format after each other.
pub fn projects() -> Vec<Project> {
    let mut all: Vec<Project> = Vec::new();
    for line in LIST.lines() {
        let words: Vec<&'static str> = line.split('|').map(str::trim).collect();
        match words[..] {
            ["project", format, name, license, repository, commit] => all.push(Project {
                format,
                name,
                license,
                repository,
                commit,
                files: Vec::new(),
            }),
            ["file", path, _checksum] => {
                if let Some(project) = all.last_mut() {
                    project.files.push(path);
                }
            }
            _ => {}
        }
    }
    all.push(Project {
        format: "PADS",
        name: "Blinker, a PADS Logic sheet",
        license: "MIT OR Apache-2.0",
        repository: "",
        commit: "",
        files: vec!["blinker.txt"],
    });
    all
}

#[cfg(test)]
mod tests {
    use super::projects;

    #[test]
    fn every_line_of_the_list_is_a_project_or_a_file() {
        let all = projects();
        let lines = super::LIST.lines();
        let told = lines
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .count();
        let files: usize = all.iter().map(|p| p.files.len()).sum();
        // The design that is part of the lab is not in the list.
        assert_eq!(told, all.len() + files - 2);
        assert!(all.iter().all(|p| !p.files.is_empty()), "{all:?}");
        for format in ["OrCAD", "EAGLE", "PADS"] {
            assert!(all.iter().any(|p| p.format == format), "{format}");
        }
    }
}
