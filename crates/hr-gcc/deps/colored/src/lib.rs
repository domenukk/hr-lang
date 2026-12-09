use std::fmt;

pub struct ColoredString(String);

impl ColoredString {
    pub fn bold(self) -> Self {
        self
    }
    pub fn red(self) -> Self {
        self
    }
    pub fn green(self) -> Self {
        self
    }
    pub fn yellow(self) -> Self {
        self
    }
    pub fn cyan(self) -> Self {
        self
    }
    pub fn dimmed(self) -> Self {
        self
    }
}

impl fmt::Display for ColoredString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub trait Colorize {
    fn red(self) -> ColoredString;
    fn green(self) -> ColoredString;
    fn yellow(self) -> ColoredString;
    fn cyan(self) -> ColoredString;
    fn dimmed(self) -> ColoredString;
    fn bold(self) -> ColoredString;
}

impl Colorize for &str {
    fn red(self) -> ColoredString {
        ColoredString(format!("\x1b[31m{self}\x1b[0m"))
    }
    fn green(self) -> ColoredString {
        ColoredString(format!("\x1b[32m{self}\x1b[0m"))
    }
    fn yellow(self) -> ColoredString {
        ColoredString(format!("\x1b[33m{self}\x1b[0m"))
    }
    fn cyan(self) -> ColoredString {
        ColoredString(format!("\x1b[36m{self}\x1b[0m"))
    }
    fn dimmed(self) -> ColoredString {
        ColoredString(format!("\x1b[2m{self}\x1b[0m"))
    }
    fn bold(self) -> ColoredString {
        ColoredString(format!("\x1b[1m{self}\x1b[0m"))
    }
}

impl Colorize for String {
    fn red(self) -> ColoredString {
        self.as_str().red()
    }
    fn green(self) -> ColoredString {
        self.as_str().green()
    }
    fn yellow(self) -> ColoredString {
        self.as_str().yellow()
    }
    fn cyan(self) -> ColoredString {
        self.as_str().cyan()
    }
    fn dimmed(self) -> ColoredString {
        self.as_str().dimmed()
    }
    fn bold(self) -> ColoredString {
        self.as_str().bold()
    }
}

impl Colorize for &String {
    fn red(self) -> ColoredString {
        self.as_str().red()
    }
    fn green(self) -> ColoredString {
        self.as_str().green()
    }
    fn yellow(self) -> ColoredString {
        self.as_str().yellow()
    }
    fn cyan(self) -> ColoredString {
        self.as_str().cyan()
    }
    fn dimmed(self) -> ColoredString {
        self.as_str().dimmed()
    }
    fn bold(self) -> ColoredString {
        self.as_str().bold()
    }
}
