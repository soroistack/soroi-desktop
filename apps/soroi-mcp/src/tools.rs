//! The tools. Each one runs an app's command line, so the app keeps its own logic.
//! A new app adds its tools to `TOOLS` and a branch to `call`.

use serde_json::{Value, json};

use crate::{apps, video};

/// How an AI app may use a tool from another device, over Soroi. See `remote`.
#[derive(Clone, Copy, PartialEq)]
pub enum Remote {
    /// Runs any command, so nobody can allow it.
    Never,
    Yes,
    /// These arguments are paths. They must be in a folder the person allowed.
    Paths(&'static [&'static str]),
    /// The answer has one path per line. Only lines in an allowed folder go out.
    Lines,
}

pub struct Tool {
    /// The binary that must be installed. The tool name starts with the app's name.
    pub bin: &'static str,
    /// The first version of `bin` that has the flag the tool uses.
    since: (u32, u32, u32),
    pub name: &'static str,
    /// A few plain words for the person, like "Read a PDF".
    pub title: &'static str,
    /// True when it changes something or opens a window. False when it only reads.
    pub changes: bool,
    pub remote: Remote,
    description: &'static str,
    /// The properties of the input schema.
    props: fn() -> Value,
    required: &'static [&'static str],
}

const NONE: (u32, u32, u32) = (0, 0, 0);

const TOOLS: &[Tool] = &[
    Tool {
        bin: "burrow",
        since: NONE,
        name: "burrow_find_files",
        title: "Find files by name",
        changes: false,
        remote: Remote::Lines,
        description: "Finds files and folders by name in the whole computer, from Burrow's index. Every word must match the name or the path, so add a folder name to search one folder, like `invoice Downloads`. Returns full paths, best match first.",
        props: || json!({ "words": { "type": "string", "description": "Words of the name or the path, like `tax 2026 pdf` or `report Downloads`." } }),
        required: &["words"],
    },
    Tool {
        bin: "burrow",
        since: NONE,
        name: "burrow_search_text",
        title: "Search inside files",
        changes: false,
        remote: Remote::Lines,
        description: "Finds files that have this text in them, in the whole computer. Returns `path:line: text` lines.",
        props: || json!({ "text": { "type": "string", "description": "The exact text, two characters or more." } }),
        required: &["text"],
    },
    Tool {
        bin: "burrow",
        since: (0, 11, 0),
        name: "burrow_trash",
        title: "Move files to the trash",
        changes: true,
        remote: Remote::Paths(&["paths"]),
        description: "Moves files or folders to the trash. The person can restore them in Burrow's Trash. Ask the person before you call it, and name what goes.",
        props: || json!({ "paths": { "type": "array", "items": { "type": "string" }, "description": "Full paths." } }),
        required: &["paths"],
    },
    Tool {
        bin: "burrow",
        since: NONE,
        name: "burrow_show",
        title: "Open a folder on the screen",
        changes: true,
        remote: Remote::Paths(&["path"]),
        description: "Opens a folder in Burrow on the person's screen. For a file, opens its folder with the file selected.",
        props: || json!({ "path": { "type": "string" } }),
        required: &["path"],
    },
    Tool {
        bin: "headroom",
        since: NONE,
        name: "headroom_disk_usage",
        title: "See what fills a folder",
        changes: false,
        remote: Remote::Paths(&["folder"]),
        description: "Scans a folder and returns its size and its 20 largest items, and the free space of its disk. Call it again on a large subfolder to go deeper.",
        props: || json!({ "folder": { "type": "string", "description": "Defaults to the home folder. `/` scans the whole disk." } }),
        required: &[],
    },
    Tool {
        bin: "headroom",
        since: NONE,
        name: "headroom_show",
        title: "Show disk usage on the screen",
        changes: true,
        remote: Remote::Paths(&["folder"]),
        description: "Opens Headroom on the person's screen, with a folder's disk usage as a sunburst.",
        props: || json!({ "folder": { "type": "string" } }),
        required: &[],
    },
    Tool {
        bin: "upkeep",
        since: NONE,
        name: "upkeep_check_updates",
        title: "Check for updates",
        changes: false,
        remote: Remote::Yes,
        description: "Checks for system and app updates without installing anything. Soroi Desktop apps are the packages that start with `soroi-`. Can take a minute.",
        props: || json!({}),
        required: &[],
    },
    Tool {
        bin: "upkeep",
        since: NONE,
        name: "upkeep_open_updates",
        title: "Open the updates page",
        changes: true,
        remote: Remote::Yes,
        description: "Opens Upkeep's Updates page on the person's screen. With packages it asks to update those packages alone, like all the `soroi-` ones that upkeep_check_updates lists. The person starts the update and gives the password there; this tool installs nothing by itself.",
        props: || json!({ "packages": { "type": "array", "items": { "type": "string" }, "description": "Packages like `soroi-burrow`. Leave it out for all updates." } }),
        required: &[],
    },
    Tool {
        bin: "soroi-dispatch",
        since: NONE,
        name: "dispatch_add_task",
        title: "Add a Dispatch task",
        changes: true,
        remote: Remote::Never,
        description: "Adds a task to Dispatch, the person's board of Claude Code tasks. It starts at once as a new card with its own Claude chat. Write the prompt as the person's first message to that chat: the goal on the first line, then what it needs to know.",
        props: || {
            json!({
                "prompt": { "type": "string" },
                "folder": { "type": "string", "description": "The project folder the task works in. Defaults to the folder this chat runs in." },
                "title": { "type": "string", "description": "The card title. Defaults to the prompt's first line." },
            })
        },
        required: &["prompt"],
    },
    Tool {
        bin: "soroi-dispatch",
        since: NONE,
        name: "dispatch_list_tasks",
        title: "List Dispatch tasks",
        changes: false,
        remote: Remote::Yes,
        description: "Lists the open tasks on the Dispatch board, by column, with their id, folder and last status.",
        props: || json!({}),
        required: &[],
    },
    Tool {
        bin: "ffmpeg",
        since: NONE,
        name: "matinee_video_info",
        title: "Read video details",
        changes: false,
        remote: Remote::Paths(&["path"]),
        description: "Returns a video's length, its video, audio and subtitle tracks, and the subtitle files next to it.",
        props: || json!({ "path": { "type": "string" } }),
        required: &["path"],
    },
    Tool {
        bin: "ffmpeg",
        since: NONE,
        name: "matinee_frames",
        title: "Look at frames of a video",
        changes: false,
        remote: Remote::Paths(&["path"]),
        description: "Returns one image with frames of a video in a grid, evenly spread between `from` and `to`, and the time of each frame. To find a scene or a person, look over the whole video first, then call it again on a shorter span for more detail. Each call costs about as much as one large image.",
        props: || {
            json!({
                "path": { "type": "string" },
                "from": { "type": "number", "description": "Seconds. Defaults to the start." },
                "to": { "type": "number", "description": "Seconds. Defaults to the end." },
                "count": { "type": "integer", "description": "Frames, 1 to 48. Defaults to 16. Fewer frames show more detail." },
            })
        },
        required: &["path"],
    },
    Tool {
        bin: "ffmpeg",
        since: NONE,
        name: "matinee_subtitles",
        title: "Read subtitles",
        changes: false,
        remote: Remote::Paths(&["path"]),
        description: "Returns a video's subtitles with their times, from a subtitle file next to it or from the video. Search the dialogue to find a scene, then check it with matinee_frames.",
        props: || {
            json!({
                "path": { "type": "string" },
                "contains": { "type": "array", "items": { "type": "string" }, "description": "Keeps the lines that have any of these words, in any case." },
                "from": { "type": "number", "description": "Seconds." },
                "to": { "type": "number", "description": "Seconds." },
                "track": { "type": "integer", "description": "A subtitle track of the video, from 0, as matinee_video_info lists them. Defaults to a file next to the video, else track 0." },
            })
        },
        required: &["path"],
    },
    Tool {
        bin: "matinee",
        since: NONE,
        name: "matinee_play",
        title: "Play a video on the screen",
        changes: true,
        remote: Remote::Paths(&["path"]),
        description: "Plays a video in Matinee on the person's screen, from a time.",
        props: || json!({ "path": { "type": "string" }, "at": { "type": "number", "description": "Seconds." } }),
        required: &["path"],
    },
    Tool {
        bin: "moorings",
        since: NONE,
        name: "moorings_dev_servers",
        title: "List dev servers",
        changes: false,
        remote: Remote::Yes,
        description: "Lists the dev servers that run on this computer: URL, HTTP state, project folder and branch, tool, uptime, PID and page title.",
        props: || json!({ "all": { "type": "boolean", "description": "Adds databases, system services and desktop apps." } }),
        required: &[],
    },
    Tool {
        bin: "mailroom",
        since: NONE,
        name: "mailroom_list_mail",
        title: "List caught mail",
        changes: false,
        remote: Remote::Yes,
        description: "Lists the mail that local apps sent and Mailroom caught, newest first, with sender, recipients, subject and the start of the text.",
        props: || json!({ "limit": { "type": "integer", "description": "Defaults to 20." } }),
        required: &[],
    },
    Tool {
        bin: "gangway",
        since: NONE,
        name: "gangway_ssh_hosts",
        title: "List SSH hosts",
        changes: false,
        remote: Remote::Yes,
        description: "Lists the SSH hosts from the person's SSH config and Gangway, with their address and whether they answer.",
        props: || json!({}),
        required: &[],
    },
    Tool {
        bin: "uplink",
        since: NONE,
        name: "uplink_wifi_networks",
        title: "List Wi-Fi networks",
        changes: false,
        remote: Remote::Yes,
        description: "Lists the Wi-Fi networks in range, with signal, security and which one is connected.",
        props: || json!({}),
        required: &[],
    },
    Tool {
        bin: "manifest",
        since: NONE,
        name: "manifest_devices",
        title: "List devices",
        changes: false,
        remote: Remote::Yes,
        description: "Lists the computer's hardware and connected devices: processor, memory, disks, USB and Bluetooth devices, battery.",
        props: || json!({ "details": { "type": "boolean", "description": "Every value of every device." } }),
        required: &[],
    },
    Tool {
        bin: "pinhole",
        since: NONE,
        name: "pinhole_convert_images",
        title: "Convert images",
        changes: true,
        remote: Remote::Paths(&["paths"]),
        description: "Converts or shrinks images. Writes new files next to the old ones and keeps the old ones.",
        props: || {
            json!({
                "paths": { "type": "array", "items": { "type": "string" } },
                "to": { "type": "string", "description": "jpg, png or webp." },
                "quality": { "type": "integer", "description": "1 to 100, for jpg and webp." },
                "max": { "type": "integer", "description": "The longest side in pixels." },
            })
        },
        required: &["paths", "to"],
    },
    Tool {
        bin: "tidings",
        since: NONE,
        name: "tidings_history",
        title: "Read past notifications",
        changes: false,
        remote: Remote::Yes,
        description: "Returns the desktop notifications the person got, newest first.",
        props: || json!({ "limit": { "type": "integer", "description": "Lines. Defaults to 60." } }),
        required: &[],
    },
    Tool {
        bin: "tidings",
        since: NONE,
        name: "tidings_notify",
        title: "Send a notification",
        changes: true,
        remote: Remote::Yes,
        description: "Shows a desktop notification to the person, for example when a long job is done.",
        props: || json!({ "summary": { "type": "string" }, "body": { "type": "string" } }),
        required: &["summary"],
    },
    Tool {
        bin: "soroi-time",
        since: NONE,
        name: "time_status",
        title: "See the running timer",
        changes: false,
        remote: Remote::Yes,
        description: "Returns the running timer of Soroi Time, like `1:23:45 Code review · Website`, and the projects.",
        props: || json!({}),
        required: &[],
    },
    Tool {
        bin: "soroi-time",
        since: NONE,
        name: "time_start",
        title: "Start a timer",
        changes: true,
        remote: Remote::Yes,
        description: "Starts a timer in Soroi Time. A project name or id starts that project with its newest description; other text starts a timer with that description.",
        props: || json!({ "text": { "type": "string" } }),
        required: &["text"],
    },
    Tool {
        bin: "soroi-time",
        since: NONE,
        name: "time_stop",
        title: "Stop the timer",
        changes: true,
        remote: Remote::Yes,
        description: "Stops the running timer of Soroi Time.",
        props: || json!({}),
        required: &[],
    },
    Tool {
        bin: "soroi-notes",
        since: (0, 6, 0),
        name: "notes_search",
        title: "Search notes",
        changes: false,
        remote: Remote::Yes,
        description: "Finds Notes pages on this computer whose title or text has this text. Returns id, title and a snippet per page. An empty text lists every page.",
        props: || json!({ "text": { "type": "string" } }),
        required: &[],
    },
    Tool {
        bin: "soroi-notes",
        since: (0, 6, 0),
        name: "notes_read",
        title: "Read a note",
        changes: false,
        remote: Remote::Yes,
        description: "Returns a Notes page as Markdown.",
        props: || json!({ "id": { "type": "string", "description": "From notes_search." } }),
        required: &["id"],
    },
    Tool {
        bin: "soroi-notes",
        since: (0, 6, 0),
        name: "notes_add",
        title: "Add a note",
        changes: true,
        remote: Remote::Yes,
        description: "Adds a page to Notes on this computer. It syncs to Soroi when the person connected an account.",
        props: || json!({ "title": { "type": "string" }, "markdown": { "type": "string", "description": "The text of the page." } }),
        required: &["title"],
    },
    Tool {
        bin: "dayglass",
        since: (0, 4, 0),
        name: "dayglass_events",
        title: "Read the calendar",
        changes: false,
        remote: Remote::Yes,
        description: "Lists the events of the person's calendars in Dayglass, day by day: time, title, place and calendar. Notes tasks with a date show too.",
        props: || {
            json!({
                "from": { "type": "string", "description": "YYYY-MM-DD. Defaults to today." },
                "days": { "type": "integer", "description": "Defaults to 7." },
            })
        },
        required: &[],
    },
    Tool {
        bin: "dayglass",
        since: (0, 4, 0),
        name: "dayglass_add_event",
        title: "Add a calendar event",
        changes: true,
        remote: Remote::Yes,
        description: "Adds an event to the calendar on this computer, which Dayglass shows.",
        props: || {
            json!({
                "title": { "type": "string" },
                "date": { "type": "string", "description": "YYYY-MM-DD." },
                "start": { "type": "string", "description": "HH:MM. Leave it out with all_day." },
                "end": { "type": "string", "description": "HH:MM." },
                "all_day": { "type": "boolean" },
                "location": { "type": "string" },
                "remind": { "type": "integer", "description": "Minutes before the start for a notification." },
            })
        },
        required: &["title", "date"],
    },
    Tool {
        bin: "swarm",
        since: (0, 4, 0),
        name: "swarm_search",
        title: "Search torrents",
        changes: false,
        remote: Remote::Yes,
        description: "Searches the torrent sources that Swarm's settings turn on, like the Internet Archive. Returns seeds, size, title, source and link, most seeds first.",
        props: || json!({ "text": { "type": "string" }, "limit": { "type": "integer", "description": "Defaults to 20." } }),
        required: &["text"],
    },
    Tool {
        bin: "swarm",
        since: NONE,
        name: "swarm_download",
        title: "Start a download",
        changes: true,
        remote: Remote::Yes,
        description: "Starts a download in Swarm from a magnet link or a .torrent URL from swarm_search. Opens Swarm on the person's screen when it does not run.",
        props: || json!({ "link": { "type": "string" } }),
        required: &["link"],
    },
    Tool {
        bin: "lookout",
        since: (0, 6, 0),
        name: "lookout_processes",
        title: "See running processes",
        changes: false,
        remote: Remote::Yes,
        description: "Returns CPU and memory use, then the 25 busiest apps, each counted with the processes it started. Use it when the computer is slow or memory is full.",
        props: || {
            json!({
                "sort": { "type": "string", "enum": ["cpu", "mem"], "description": "Defaults to cpu." },
                "filter": { "type": "string", "description": "Keeps processes whose name, command, user or folder has this text." },
            })
        },
        required: &[],
    },
    Tool {
        bin: "earshot",
        since: (0, 5, 0),
        name: "earshot_devices",
        title: "List sound devices",
        changes: false,
        remote: Remote::Yes,
        description: "Lists the sound outputs and inputs with their volume (* is the default), and the apps that play or record.",
        props: || json!({}),
        required: &[],
    },
    Tool {
        bin: "earshot",
        since: (0, 5, 0),
        name: "earshot_set",
        title: "Change the sound",
        changes: true,
        remote: Remote::Yes,
        description: "Changes sound: makes a device the default output or input, sets a volume, or mutes. A device is any part of its name from earshot_devices; leave it out for the default output.",
        props: || {
            json!({
                "default": { "type": "boolean", "description": "Makes `device` the default." },
                "volume": { "type": "integer", "description": "Percent, 0 to 150." },
                "mute": { "type": "boolean" },
                "device": { "type": "string" },
            })
        },
        required: &[],
    },
    Tool {
        bin: "lineup",
        since: (0, 5, 0),
        name: "lineup_screens",
        title: "List screens",
        changes: false,
        remote: Remote::Yes,
        description: "Lists the screens: name, model, resolution, place, scale and brightness.",
        props: || json!({}),
        required: &[],
    },
    Tool {
        bin: "lineup",
        since: (0, 5, 0),
        name: "lineup_brightness",
        title: "Set the brightness",
        changes: true,
        remote: Remote::Yes,
        description: "Sets the brightness of a screen, or of every screen that allows it.",
        props: || json!({ "percent": { "type": "integer" }, "screen": { "type": "string", "description": "Any part of its name or model." } }),
        required: &["percent"],
    },
    Tool {
        bin: "tailor",
        since: (0, 6, 0),
        name: "tailor_settings",
        title: "Read desktop settings",
        changes: false,
        remote: Remote::Yes,
        description: "Returns the desktop settings: dark or light scheme, themes, fonts, cursor, keyboard layouts, night light and the default apps.",
        props: || json!({}),
        required: &[],
    },
    Tool {
        bin: "tailor",
        since: (0, 6, 0),
        name: "tailor_set",
        title: "Change a desktop setting",
        changes: true,
        remote: Remote::Yes,
        description: "Changes one desktop setting. `scheme`: dark, light or default. `night` (night light): off, on or schedule. `keyboard`: the layouts, like `us,ru`. `default`: a kind and an app, like `browser firefox`; kinds are browser, mail, files, terminal, text, images, video, music, pdf, sheets and docs.",
        props: || {
            json!({
                "setting": { "type": "string", "enum": ["scheme", "night", "keyboard", "default"] },
                "value": { "type": "string" },
            })
        },
        required: &["setting", "value"],
    },
    Tool {
        bin: "backdrop",
        since: NONE,
        name: "backdrop_status",
        title: "See the wallpaper",
        changes: false,
        remote: Remote::Yes,
        description: "Returns the wallpaper: the picture or the set that changes with the time, the image now, the next change and the sets in the library.",
        props: || json!({}),
        required: &[],
    },
    Tool {
        bin: "backdrop",
        since: (0, 7, 0),
        name: "backdrop_set",
        title: "Set the wallpaper",
        changes: true,
        remote: Remote::Yes,
        description: "Sets the wallpaper to an image file, or to a set from the library that changes with the time.",
        props: || json!({ "image_or_set": { "type": "string", "description": "A full path to an image, or a set name from backdrop_status." } }),
        required: &["image_or_set"],
    },
    Tool {
        bin: "viewfinder",
        since: (0, 6, 0),
        name: "viewfinder_screenshot",
        title: "Take a screenshot",
        changes: false,
        remote: Remote::Yes,
        description: "Takes a screenshot of the person's screen and returns it as an image, to see what they see. Needs ffmpeg.",
        props: || json!({ "monitor": { "type": "string", "description": "One monitor by name, on Hyprland. Defaults to all." } }),
        required: &[],
    },
    Tool {
        bin: "tether",
        since: NONE,
        name: "tether_open",
        title: "Run a command in a terminal",
        changes: true,
        remote: Remote::Never,
        description: "Opens a terminal on the person's screen, in a folder, and runs a command there that they can watch, like a dev server.",
        props: || {
            json!({
                "folder": { "type": "string" },
                "command": { "type": "string", "description": "A shell command. Leave it out for a plain shell." },
            })
        },
        required: &[],
    },
    Tool {
        bin: "soroi-sheets",
        since: (0, 6, 0),
        name: "sheets_read",
        title: "Read a spreadsheet",
        changes: false,
        remote: Remote::Paths(&["path"]),
        description: "Returns a tab of a spreadsheet file (.xlsx, .ods, .csv, .tsv) as CSV with the computed values, and the names of its tabs.",
        props: || json!({ "path": { "type": "string" }, "tab": { "type": "string", "description": "A tab name or number. Defaults to the first." } }),
        required: &["path"],
    },
    Tool {
        bin: "soroi-docs",
        since: (0, 4, 0),
        name: "docs_read",
        title: "Read a Word file",
        changes: false,
        remote: Remote::Paths(&["path"]),
        description: "Returns the text of a Word file (.docx), with # before headings and - before list items.",
        props: || json!({ "path": { "type": "string" } }),
        required: &["path"],
    },
    Tool {
        bin: "soroi-pdf",
        since: (0, 2, 0),
        name: "pdf_read",
        title: "Read a PDF",
        changes: false,
        remote: Remote::Paths(&["path"]),
        description: "Returns the text of a PDF, page by page.",
        props: || {
            json!({
                "path": { "type": "string" },
                "first": { "type": "integer", "description": "The first page. Defaults to 1." },
                "last": { "type": "integer", "description": "The last page. Defaults to the end." },
            })
        },
        required: &["path"],
    },
    Tool {
        bin: "soroi-photos",
        since: NONE,
        name: "photos_backup_status",
        title: "See the photo backup",
        changes: false,
        remote: Remote::Yes,
        description: "Returns whether the photo backup to Soroi Photos runs, and how far it is.",
        props: || json!({}),
        required: &[],
    },
    Tool {
        bin: "mailroom",
        since: (0, 5, 0),
        name: "mailroom_read",
        title: "Read a caught mail",
        changes: false,
        remote: Remote::Yes,
        description: "Returns one caught mail: headers, text, links and attachments. Use it for sign-in links and codes that a local app sent.",
        props: || json!({ "id": { "type": "string", "description": "From mailroom_list_mail." } }),
        required: &["id"],
    },
    Tool {
        bin: "uplink",
        since: NONE,
        name: "uplink_connect",
        title: "Connect to a Wi-Fi network",
        changes: true,
        remote: Remote::Yes,
        description: "Connects to a Wi-Fi network. Opens Uplink on the person's screen, which asks for the password when it needs one.",
        props: || json!({ "network": { "type": "string", "description": "The SSID from uplink_wifi_networks." } }),
        required: &["network"],
    },
];

pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

/// The tools of the installed apps.
pub fn installed() -> Vec<&'static Tool> {
    let mut versions = std::collections::HashMap::new();
    TOOLS
        .iter()
        .filter(|t| apps::find(t.bin).is_some())
        .filter(|t| t.since == NONE || *versions.entry(t.bin).or_insert_with(|| apps::version(t.bin)) >= Some(t.since))
        .collect()
}

/// Tools in the `tools/list` form.
pub fn describe(tools: &[&Tool]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "title": t.title,
                "description": t.description,
                "inputSchema": { "type": "object", "properties": (t.props)(), "required": t.required },
                "annotations": { "title": t.title, "readOnlyHint": !t.changes, "destructiveHint": t.changes },
            })
        })
        .collect()
}

/// Runs a tool. A tool that lists files leaves out the lines that `keep` refuses.
pub fn call(name: &str, args: &Value, keep: &dyn Fn(&str) -> bool) -> Result<Vec<Value>, String> {
    let kept = |out: String| none_found(out.lines().filter(|l| keep(l)).collect::<Vec<_>>().join("\n"));
    let tool = find(name).ok_or_else(|| format!("unknown tool {name}"))?;
    for key in tool.required {
        if args.get(key).is_none_or(Value::is_null) {
            return Err(format!("{name} needs {key}"));
        }
    }
    let s = |k: &str| args[k].as_str().unwrap_or_default().trim().to_string();
    let n = |k: &str| args[k].as_f64();
    let paths = |k: &str| -> Vec<String> {
        args[k]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|p| apps::path(p).display().to_string())
            .collect()
    };
    let folder =
        |k: &str| apps::path(&Some(s(k)).filter(|f| !f.is_empty()).unwrap_or("~".into())).display().to_string();
    let out = match name {
        "burrow_find_files" => apps::first_lines(&kept(apps::run("burrow", &["--find", &s("words")], None)?), 100),
        "burrow_search_text" => apps::first_lines(&kept(apps::run("burrow", &["--grep", &s("text")], None)?), 100),
        "burrow_trash" => {
            let paths = paths("paths");
            let mut a = vec!["--trash"];
            a.extend(paths.iter().map(String::as_str));
            apps::run("burrow", &a, None)?
        }
        "burrow_show" => opened("burrow", &[&apps::path(&s("path")).display().to_string()])?,
        "headroom_disk_usage" => {
            let folder = folder("folder");
            let usage = apps::run("headroom", &["--print", &folder], None)?;
            // An item line ends with "%  name".
            let shown = |l: &&str| l.split_once("%  .").is_none_or(|(_, name)| keep(&format!("{folder}/.{name}")));
            let usage = usage.lines().filter(shown).collect::<Vec<_>>().join("\n");
            let free = apps::run("df", &["-h", &folder], None).unwrap_or_default();
            format!("{usage}\n\n{free}")
        }
        "headroom_show" => opened("headroom", &[&folder("folder")])?,
        "upkeep_check_updates" => match apps::output("upkeep", &["--check"], None)? {
            // 3 means something needs attention, which is the answer, not a failure.
            (0 | 3, out, _) => out,
            (_, _, err) => return Err(format!("upkeep: {err}")),
        },
        "upkeep_open_updates" => {
            let packages: Vec<&str> =
                args["packages"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if packages.len() > 1 && apps::version("upkeep") < Some((0, 11, 0)) {
                return Err("Upkeep updates several packages at once from 0.11.0 on. Update upkeep first.".into());
            }
            match packages.join(",") {
                p if p.is_empty() => opened("upkeep", &["--page", "updates"])?,
                p => opened("upkeep", &["--update", &p])?,
            }
        }
        "dispatch_add_task" => {
            let dir = match s("folder") {
                f if f.is_empty() => std::env::current_dir().map_err(|e| e.to_string())?,
                f => apps::path(&f),
            };
            if !dir.is_dir() {
                return Err(format!("{} is not a folder", dir.display()));
            }
            let mut a = vec!["--spawn".to_string()];
            if !s("title").is_empty() {
                a.extend(["--title".into(), s("title")]);
            }
            a.push(s("prompt"));
            let a: Vec<&str> = a.iter().map(String::as_str).collect();
            apps::run("soroi-dispatch", &a, Some(&dir))?
        }
        "dispatch_list_tasks" => apps::run("soroi-dispatch", &["--list"], None)?,
        "matinee_video_info" => video::info(&apps::path(&s("path")))?,
        "matinee_frames" => {
            let count = args["count"].as_u64().unwrap_or(16).clamp(1, 48) as usize;
            return video::frames(&apps::path(&s("path")), n("from"), n("to"), count);
        }
        "matinee_subtitles" => {
            let words: Vec<String> = args["contains"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_lowercase)
                .collect();
            let track = args["track"].as_u64().map(|t| t as usize);
            video::subtitles(&apps::path(&s("path")), track, &words, n("from"), n("to"))?
        }
        "matinee_play" => {
            let path = apps::path(&s("path")).display().to_string();
            match n("at") {
                Some(at) => opened("matinee", &[&path, "--start", &format!("{at:.0}")])?,
                None => opened("matinee", &[&path])?,
            }
        }
        "moorings_dev_servers" => {
            let all = args["all"].as_bool() == Some(true);
            apps::run("moorings", if all { &["--list", "--all"] } else { &["--list"] }, None)?
        }
        "mailroom_list_mail" => {
            let mail: Value =
                serde_json::from_str(&apps::run("mailroom", &["--json"], None)?).map_err(|e| e.to_string())?;
            let limit = args["limit"].as_u64().unwrap_or(20) as usize;
            let kept: Vec<&Value> = mail.as_array().into_iter().flatten().take(limit).collect();
            serde_json::to_string(&kept).map_err(|e| e.to_string())?
        }
        "gangway_ssh_hosts" => apps::run("gangway", &["--list"], None)?,
        "uplink_wifi_networks" => apps::run("uplink", &["--networks"], None)?,
        "manifest_devices" => {
            let details = args["details"].as_bool() == Some(true);
            apps::run("manifest", if details { &["--list", "--details"] } else { &["--list"] }, None)?
        }
        "pinhole_convert_images" => {
            let mut a = vec!["--convert".to_string()];
            a.extend(paths("paths"));
            a.extend(["--to".into(), s("to")]);
            if let Some(q) = args["quality"].as_u64() {
                a.extend(["--quality".into(), q.to_string()]);
            }
            if let Some(m) = args["max"].as_u64() {
                a.extend(["--max".into(), m.to_string()]);
            }
            let a: Vec<&str> = a.iter().map(String::as_str).collect();
            apps::run("pinhole", &a, None)?
        }
        "tidings_history" => {
            let limit = args["limit"].as_u64().unwrap_or(60) as usize;
            apps::first_lines(&apps::run("tidings", &["--list"], None)?, limit)
        }
        "tidings_notify" => {
            let summary = s("summary");
            let body = s("body");
            let mut a = vec!["send", "--app", "AI", &summary];
            if !body.is_empty() {
                a.push(&body);
            }
            apps::run("tidings", &a, None)?;
            "Sent.".into()
        }
        "time_status" => {
            let running = apps::run("soroi-time", &["--status"], None)?;
            let projects = apps::run("soroi-time", &["--projects"], None).unwrap_or_default();
            let running = if running.is_empty() { "No timer runs.".into() } else { format!("Running: {running}") };
            format!("{running}\n\nProjects (id, name, client):\n{projects}")
        }
        "time_start" => {
            apps::run("soroi-time", &["--start", &s("text")], None)?;
            apps::run("soroi-time", &["--status"], None)?
        }
        "time_stop" => {
            let running = apps::run("soroi-time", &["--status"], None)?;
            // --toggle starts the last timer again when none runs.
            if running.is_empty() {
                return Ok(vec![text("No timer runs.")]);
            }
            apps::run("soroi-time", &["--toggle"], None)?;
            format!("Stopped {running}")
        }
        "notes_search" => none_found(apps::run("soroi-notes", &["--search", &s("text")], None)?),
        "notes_read" => apps::run("soroi-notes", &["--show", &s("id")], None)?,
        "notes_add" => apps::run_with_input("soroi-notes", &["--add", &s("title")], &s("markdown"))?,
        "dayglass_events" => {
            let mut a = vec!["--events".to_string()];
            if !s("from").is_empty() || args["days"].is_u64() {
                let today = apps::run("date", &["+%Y-%m-%d"], None)?;
                a.push(if s("from").is_empty() { today } else { s("from") });
            }
            if let Some(d) = args["days"].as_u64() {
                a.push(d.min(366).to_string());
            }
            let a: Vec<&str> = a.iter().map(String::as_str).collect();
            none_found(apps::run("dayglass", &a, None)?)
        }
        "dayglass_add_event" => {
            let mut a: Vec<String> =
                vec!["--add-event".into(), "--title".into(), s("title"), "--date".into(), s("date")];
            if args["all_day"].as_bool() == Some(true) {
                a.push("--all-day".into());
            }
            for k in ["start", "end", "location"] {
                if !s(k).is_empty() {
                    a.extend([format!("--{k}"), s(k)]);
                }
            }
            if let Some(m) = args["remind"].as_u64() {
                a.extend(["--remind".into(), m.to_string()]);
            }
            let a: Vec<&str> = a.iter().map(String::as_str).collect();
            apps::run("dayglass", &a, None)?
        }
        "swarm_search" => {
            let limit = args["limit"].as_u64().unwrap_or(20) as usize;
            apps::first_lines(&none_found(apps::run("swarm", &["--search", &s("text")], None)?), limit)
        }
        "swarm_download" => opened("swarm", &[&s("link")])?,
        "lookout_processes" => {
            let sort = if s("sort") == "mem" { "mem" } else { "cpu" };
            let filter = s("filter");
            let mut a = vec!["--list", sort];
            if !filter.is_empty() {
                a.push(&filter);
            }
            apps::run("lookout", &a, None)?
        }
        "earshot_devices" => apps::run("earshot", &["--list"], None)?,
        "earshot_set" => {
            let device = s("device");
            let mut said = Vec::new();
            if args["default"].as_bool() == Some(true) {
                if device.is_empty() {
                    return Err("default needs a device".into());
                }
                said.push(apps::run("earshot", &["--default", &device], None)?);
            }
            if let Some(v) = args["volume"].as_u64() {
                let v = v.to_string();
                let mut a = vec!["--volume", &v];
                if !device.is_empty() {
                    a.push(&device);
                }
                said.push(apps::run("earshot", &a, None)?);
            }
            if let Some(m) = args["mute"].as_bool() {
                let mut a = vec!["--mute", if m { "on" } else { "off" }];
                if !device.is_empty() {
                    a.push(&device);
                }
                said.push(apps::run("earshot", &a, None)?);
            }
            if said.is_empty() {
                return Err("earshot_set needs default, volume or mute".into());
            }
            said.join("\n")
        }
        "lineup_screens" => apps::run("lineup", &["--list"], None)?,
        "lineup_brightness" => {
            let p = args["percent"].as_u64().unwrap_or(100).min(100).to_string();
            let screen = s("screen");
            let mut a = vec!["--brightness", &p];
            if !screen.is_empty() {
                a.push(&screen);
            }
            apps::run("lineup", &a, None)?
        }
        "tailor_settings" => apps::run("tailor", &["--status"], None)?,
        "tailor_set" => {
            let value = s("value");
            let mut a = vec!["--set".to_string(), s("setting")];
            a.extend(value.split_whitespace().map(String::from));
            let a: Vec<&str> = a.iter().map(String::as_str).collect();
            apps::run("tailor", &a, None)?
        }
        "backdrop_status" => apps::run("backdrop", &["--status"], None)?,
        "backdrop_set" => {
            apps::run("backdrop", &["--set", &apps::path(&s("image_or_set")).display().to_string()], None)
                .or_else(|_| apps::run("backdrop", &["--set", &s("image_or_set")], None))?
        }
        "viewfinder_screenshot" => return video::screenshot(&s("monitor")),
        "tether_open" => {
            let dir = folder("folder");
            match s("command") {
                c if c.is_empty() => opened("tether", &["--directory", &dir])?,
                c => opened("tether", &["--directory", &dir, "--hold", "--", "sh", "-c", &c])?,
            }
        }
        "sheets_read" => {
            let path = apps::path(&s("path")).display().to_string();
            let tab = s("tab");
            let mut a = vec!["--print", &path];
            if !tab.is_empty() {
                a.push(&tab);
            }
            apps::first_lines(&apps::run("soroi-sheets", &a, None)?, 500)
        }
        "docs_read" => apps::first_lines(
            &apps::run("soroi-docs", &["--print", &apps::path(&s("path")).display().to_string()], None)?,
            2000,
        ),
        "pdf_read" => {
            let path = apps::path(&s("path")).display().to_string();
            let first = args["first"].as_u64().unwrap_or(1).to_string();
            let last = args["last"].as_u64().map(|l| l.to_string());
            let mut a = vec!["--text", &path, &first];
            if let Some(l) = &last {
                a.push(l);
            }
            apps::first_lines(&apps::run("soroi-pdf", &a, None)?, 3000)
        }
        "photos_backup_status" => apps::run("soroi-photos", &["--status"], None)?,
        "mailroom_read" => apps::run("mailroom", &["--show", &s("id")], None)?,
        "uplink_connect" => opened("uplink", &["--connect", &s("network")])?,
        _ => unreachable!("every tool in TOOLS has a branch"),
    };
    Ok(vec![text(&out)])
}

pub fn text(t: &str) -> Value {
    json!({ "type": "text", "text": t })
}

fn opened(bin: &str, args: &[&str]) -> Result<String, String> {
    apps::open(bin, args)?;
    Ok(format!("Opened {bin} on the person's screen."))
}

fn none_found(out: String) -> String {
    if out.is_empty() { "Nothing found.".into() } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_unique_name_and_its_required_inputs() {
        let mut names = std::collections::HashSet::new();
        for t in TOOLS {
            assert!(names.insert(t.name), "{} twice", t.name);
            assert!(
                t.name.starts_with(t.bin.trim_start_matches("soroi-")) || t.bin == "ffmpeg",
                "{} lacks its app",
                t.name
            );
            let props = (t.props)();
            for r in t.required {
                assert!(props.get(r).is_some(), "{} requires {r}, which it lacks", t.name);
            }
        }
    }

    #[test]
    fn a_missing_input_is_an_error() {
        assert_eq!(call("burrow_find_files", &json!({}), &|_| true).unwrap_err(), "burrow_find_files needs words");
        assert!(call("nope", &json!({}), &|_| true).is_err());
    }
}
