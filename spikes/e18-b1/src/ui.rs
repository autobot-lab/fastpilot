//! All output goes through here, so the phone's own numbers and name can be taken out in one place.

use crate::Res;
use std::{error::Error, io::Write, time::Duration};

/// A step failed and was already reported.
pub struct Stop;

pub struct Ui<'a> {
    hide: Vec<String>,
    out: &'a mut (dyn Write + Send),
}

impl<'a> Ui<'a> {
    pub fn new(out: &'a mut (dyn Write + Send)) -> Self {
        Self {
            hide: Vec::new(),
            out,
        }
    }

    pub fn hide(&mut self, secret: &str) {
        // ponytail: a name like "iPhone" or "Al" is left in, or it would eat the model and normal
        // words. The tool never prints the name itself; this only covers names in error texts.
        if secret.chars().count() < 3 || secret.eq_ignore_ascii_case("iphone") {
            return;
        }
        let parts = [secret.to_string(), secret.replace('-', "")];
        for s in parts.into_iter().map(|s| s.to_ascii_lowercase()) {
            if !self.hide.contains(&s) {
                self.hide.push(s);
            }
        }
        self.hide.sort_by_key(|s| std::cmp::Reverse(s.len()));
    }

    pub fn line(&mut self, text: &str) {
        const MARK: &str = "[hidden]";
        // The phone chooses some of this text: no terminal control codes.
        let mut text: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        for secret in &self.hide {
            // ASCII lower case keeps byte positions. Going on after the mark, not from the start:
            // a phone can be named "hidden".
            let mut from = 0;
            while let Some(i) = text[from..].to_ascii_lowercase().find(secret) {
                let i = from + i;
                text.replace_range(i..i + secret.len(), MARK);
                from = i + MARK.len();
            }
        }
        // A closed pipe must not stop a step half way.
        let _ = writeln!(self.out, "{text}");
    }

    pub fn pass(&mut self, text: &str) {
        self.line(&format!("PASS  {text}"));
    }

    pub fn fail(&mut self, text: &str) {
        self.line(&format!("FAIL  {text}"));
    }

    /// Runs one step. A failure prints the original error and `?` in the caller ends the run.
    pub async fn step<T>(
        &mut self,
        name: &str,
        work: impl Future<Output = Res<T>>,
    ) -> Result<T, Stop> {
        const LIMIT: Duration = Duration::from_secs(180);
        // Boxed: idevice keeps big buffers in its futures, too much for a 2 MB stack.
        let error = match tokio::time::timeout(LIMIT, Box::pin(work)).await {
            Ok(Ok(value)) => return Ok(value),
            Ok(Err(e)) => chain(&*e),
            Err(_) => format!("no answer after {} seconds", LIMIT.as_secs()),
        };
        self.fail(&format!("{name}: {error}"));
        Err(Stop)
    }
}

/// The error and its causes. `idevice` often puts the useful part only in the cause.
pub fn chain(e: &(dyn Error + 'static)) -> String {
    let mut text = e.to_string();
    let mut next = e.source();
    while let Some(e) = next {
        let cause = e.to_string();
        if !text.ends_with(&cause) {
            text = format!("{text}: {cause}");
        }
        next = e.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_ids_in_every_spelling() {
        let mut out = Vec::new();
        let mut ui = Ui::new(&mut out);
        for s in [
            "00008150-00AB12CD34EF001E",
            "Dana's Phone",
            "iPhone",
            "ab12cd34ef001e",
        ] {
            ui.hide(s);
        }
        ui.line("iPhone18,1 0000815000ab12cd34ef001e 0xAB12CD34EF001E dana's phone\x1b[2J");
        let hidden = "iPhone18,1 [hidden] 0x[hidden] [hidden] [2J\n";
        assert_eq!(String::from_utf8(out).unwrap(), hidden);
    }

    #[test]
    fn a_phone_named_like_the_mark_does_not_hang() {
        let mut out = Vec::new();
        let mut ui = Ui::new(&mut out);
        ui.hide("hidden");
        ui.line("a hidden b");
        assert_eq!(out, b"a [hidden] b\n");
    }
}
