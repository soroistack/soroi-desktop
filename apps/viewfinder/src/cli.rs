use std::path::PathBuf;

use crate::theme::Choice;

pub const USAGE: &str = "usage: viewfinder [command] [options]

Takes screenshots and screen recordings on Hyprland and macOS.

  viewfinder               Freezes the screen so you can select an area. Stops the recording
                           when one runs, so one key can start and stop it.
  viewfinder edit <png>    Opens an image in the editor. Saves to <name>-edited.png.
  viewfinder trim <video>  Opens a video in the trimmer. Saves to <name>-edited.mp4.
  viewfinder stop          Stops the recording and opens the trimmer.
  viewfinder shot <png>    Saves the whole screen to this file, without a window. --monitor picks
                           one monitor on Hyprland.

Options:
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Select keys: drag an area or click a window. Enter marks it up, C copies it, R records it,
A takes the whole screen, Esc cancels.

macOS: viewfinder uses the system selection (drag an area, or Space for a window), then opens the
editor. viewfinder record screen records the main screen, viewfinder record \"x,y wxh\" an area.";

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Launch,
    Select,
    Edit(PathBuf),
    Trim(PathBuf),
    Record(String),
    Stop,
    Shot(PathBuf),
}

#[derive(Clone, Debug)]
pub struct Options {
    pub cmd: Cmd,
    pub theme: Option<Choice>,
    /// Test runs: renders the window into this PNG, then quits.
    pub screenshot: Option<PathBuf>,
    pub monitor: Option<String>,
    /// Test runs: uses this image instead of a grim capture.
    pub frozen: Option<PathBuf>,
    /// The file is a new capture in the runtime folder, not a file the user opened.
    pub fresh: bool,
    /// Test runs: starts the overlay with this area selected, as `x,y,w,h` in logical pixels.
    pub area: Option<[f32; 4]>,
    /// Test runs: fills the editor with sample marks.
    pub sample: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options {
            cmd: Cmd::Launch,
            theme: None,
            screenshot: None,
            monitor: None,
            frozen: None,
            fresh: false,
            area: None,
            sample: false,
        };
        let mut it = args.iter();
        let mut positional = Vec::new();
        while let Some(a) = it.next() {
            let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
            match a.as_str() {
                "--theme" => o.theme = Some(Choice::from_key(&value()?).ok_or("unknown theme")?),
                "--screenshot" => o.screenshot = Some(PathBuf::from(value()?)),
                "--monitor" => o.monitor = Some(value()?),
                "--frozen" => o.frozen = Some(PathBuf::from(value()?)),
                "--fresh" => o.fresh = true,
                "--sample" => o.sample = true,
                "--area" => {
                    let v: Vec<f32> = value()?
                        .split(',')
                        .filter_map(|s| s.trim().parse().ok())
                        .collect();
                    o.area = Some(v.try_into().map_err(|_| "--area needs x,y,w,h")?);
                }
                s if s.starts_with("--") => return Err(format!("unknown option {s}")),
                s => positional.push(s.to_string()),
            }
        }
        let mut pos = positional.into_iter();
        let file = |p: Option<String>, cmd: &str| {
            p.map(PathBuf::from).ok_or(format!("{cmd} needs a file"))
        };
        o.cmd = match pos.next().as_deref() {
            None => Cmd::Launch,
            Some("select") => Cmd::Select,
            Some("edit") => Cmd::Edit(file(pos.next(), "edit")?),
            Some("trim") => Cmd::Trim(file(pos.next(), "trim")?),
            Some("record") => Cmd::Record(
                pos.next()
                    .ok_or("record needs a geometry like \"0,0 640x480\"")?,
            ),
            Some("stop") => Cmd::Stop,
            Some("shot") => Cmd::Shot(file(pos.next(), "shot")?),
            Some(other) => return Err(format!("unknown command {other}")),
        };
        if let Some(extra) = pos.next() {
            return Err(format!("unexpected {extra}"));
        }
        Ok(o)
    }

    /// The options a child window inherits.
    pub fn passed_on(&self) -> Vec<String> {
        match self.theme {
            Some(c) => vec!["--theme".into(), c.key().into()],
            None => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Options, String> {
        Options::parse(&s.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn commands_parse() {
        assert_eq!(parse("").unwrap().cmd, Cmd::Launch);
        assert_eq!(
            parse("edit /a.png --fresh").unwrap().cmd,
            Cmd::Edit("/a.png".into())
        );
        assert!(parse("edit /a.png --fresh").unwrap().fresh);
        assert_eq!(
            parse("select --area 1,2,3,4").unwrap().area,
            Some([1.0, 2.0, 3.0, 4.0])
        );
        assert!(parse("edit").is_err());
        assert!(parse("bogus").is_err());
        assert!(parse("--area 1,2").is_err());
    }
}
