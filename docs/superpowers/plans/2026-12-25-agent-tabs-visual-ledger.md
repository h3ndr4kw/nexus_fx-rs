# Visual ledger: agent tabs and the Agents panel

What was seen on 2026-12-25, on Windows 11 at 125 % scale, with Claude Code 2.1.358. Every run had
its own empty home folder. Titles and states come from a small program that drove a real `Workspace`
(not kept); the pictures from a debug build of the app.

## 1. Claude Code in a local tab

| Moment | Raw title | Shown |
|---|---|---|
| just started | `claude`, then `✳ Claude Code` | Claude Code, Idle |
| "Trust this folder?" | `claude` | Claude Code, **Waiting** |
| at work | `◐ Ping localhost seven times`, `◑ …` (about one change a second) | the task, **Working** |
| "Do you want to proceed?" | `✳ Ping localhost seven times` | the task, **Waiting** |
| "Do you want to create / make this edit to …?" | `✳ …` | the task, **Waiting** |
| "Do you want to allow Claude to fetch this content?" | `✳ …` | the task, **Waiting** |
| a plan: "Would you like to proceed?" | `✳ …` | the task, **Waiting** |
| a form, and its "Submit answers" | `✳ …` | the task, **Waiting** |
| the create question and a form in a named session (`-n Probe`) | `✳ Probe` | Probe, **Waiting** |
| done | `✳ Single word reply` | the task, **Idle** |
| after `/exit` | empty, then `C:\WINDOWS\system32\cmd.exe` | the session's name again |

- **Found and mended after the final review:** the questions to create, edit and fetch, plans, "Submit
  answers" and every question of a named session were shown as Idle. Their screens were recorded and
  are tests now (`recorded_screens`). They were left with Esc; no file was changed.

Each change was shown within about 0.5 s. In the app itself a Claude Code in a tab that was not in front
was shown as `Lighthouse story`, Working, in the strip and in the panel.

## 2. Over SSH, on the Debian server

Claude Code is **not installed there**, so its titles were written with `printf`.

- Outside tmux: `✳ Fix login` gave Idle, `⠋ Fix login` Working. zsh puts its own title back
  (`hendra@debian:~`) at the next prompt, and the agent went with it.
- In tmux nothing arrives by default. With `set -g set-titles on` **and**
  `set -g set-titles-string '#T'` it works as outside. (The default string puts the session and window
  name in front of the title, so `set-titles on` alone is not enough; README and design say so now.)

## 3. Antigravity CLI

- In a local tab: **not checked.** `agy` is not on this PC.
- It is on the Debian server, where it was opened once to see its first screen. It was not signed in
  and showed `Select login method`; it had set no title by then. Its Working and Waiting screens are
  still those of herdr's rules, never seen here.

## 3b. OpenCode 2.5.1, over SSH on the Debian server

Added after the owner tried it there and nothing changed. It ran in a home folder of its own with updates
off, over a real `Workspace` connection:

| Moment | Raw title | Shown |
|---|---|---|
| first screen | `OpenCode` | OpenCode, Idle |
| at work | `OpenCode` (the session has no name yet) | OpenCode, **Working** |
| "Permission required" | `OpenCode` | OpenCode, **Waiting** |
| done; it names the session | `OC \| Run echo hi` | Run echo hi, **Idle** |
| its question with numbered answers | `OC \| Run echo hi` | Run echo hi, **Waiting** |
| after `/rename` | `OC \| Penjelasan project` | Penjelasan project, Idle |
| after Ctrl+C | empty, then `hendra@debian:~` | the session's name again |

Not checked: OpenCode in a local tab with the real program (it is not on this PC), and in tmux.

## 4. Looks

Pill (dark), Classic (light, Tab Width `Auto`, sidebar 260 px), Attached (dark, sidebar 110 px), and
14 agents: icons, texts, the dot of a waiting agent and the dimmed idle ones are readable in all; long
titles end in `…`; with 14 agents the panel stops at 45 % and scrolls, the groups above keep the rest.

- **Found and mended:** a turned icon had a thin line beside it. gpui turned the finished picture and
  took in the edge of its neighbour in the texture atlas. The icon is now drawn turned (8 drawings).
- The left sidebar is closed when the app starts, as before; the panel shows once it is open.

- **Changed at the owner's wish, after herdr's own window:** the icon stands still; a ring turns before the
  close button, at the right end of a new line above the terminal, and in the panel's row after the time.
  Looked at again in Pill (dark), Classic (light, `Auto`) and Attached (dark, sidebar 150 px).

## 5. CPU use (debug build, 15 s, 10 local tabs)

| | of one core |
|---|---|
| no agents | 1.0 % |
| 5 idle agents | 1.4 % |
| 1 working agent, its icon turning | 11.1 % |

The turning icon draws the window 8 times a second. A release build was not measured.

Looking for an agent among 12 processes named `node` under one shell: 0.4 ms a round (9 ms the first
time) in a debug build. Before, the reviewer had measured 73 ms every round, in a release build.

## To compare by the owner

- `agy` at work and asking something, on a PC or server where it is signed in.
- Whether the icons are to your taste: they are drawn for this app, not the logos.
