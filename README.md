# Haven

**A work safe browser for the Mac. The filter is built in and has no off switch.**

## Dear Google,

We are building Haven, a work safe browser: one you can open at work, in class or on a shared screen and know that nothing unsuitable will appear.

Most of that web is yours. We search with Google, watch and publish on YouTube, and keep our mail, files and calendars with you. A work safe browser is only useful if all of that keeps working.

Today, the usual answer is a browser extension. An extension can be switched off in two clicks, often doesn't run in private windows, and has to be set up again in every profile. That is hard to rely on.

So we put the filter inside the browser. Haven has no setting to disable it, no private mode and no extensions. It forces SafeSearch on. Everything else should simply work.

**What we are asking for**

1. **Please keep the door open for small browsers.** Your [sign in rules](https://developers.googleblog.com/en/guidance-to-developers-affected-by-our-effort-to-block-less-secure-browsers-and-applications/) exist to protect people from apps that spy on passwords, and we agree with that goal. Haven is open source so that you, or anyone, can check that it doesn't. It uses Apple's WebKit engine, and it puts its own name in its user agent.
2. **Please give small browsers a way to be reviewed.** We would gladly go through a check to be recognised as a safe place to sign in.
3. **Please let people lock SafeSearch on their own account.** Someone who chooses a work safe setup should be able to make it stick, with a waiting period before it can be undone.

If you work at Google and want to talk, please [open an issue](https://github.com/bluzeey/haven-browser/issues).

Thank you,
The people building Haven

*Haven is an independent project. It is not made, endorsed or reviewed by Google.*

## What it does

- Blocks about 645,000 sites that aren't safe for work, plus web proxies and Tor. VPN sites are allowed.
- Blocks searches that aren't safe for work, and locks safe search on Google, Bing and DuckDuckGo. Search engines it can't lock are blocked.
- Stops pages that are labelled or worded as not safe for work, and hides posts Reddit marks that way.
- Keeps news, health and education searches open where it can.
- Blocks many ads, and has tabs, bookmarks, downloads and find on page.

It is written in Rust on the WebKit engine that comes with macOS, so the app is about 15 MB.

## What it can't do

- **It only covers itself.** Another browser gets around it, and so does changing this code. For a stronger lock, add a filter for the whole Mac and let someone you trust hold the admin password.
- New sites that are on no list are caught only by their name or text. Some will slip through, and some harmless pages may be blocked.
- The filter for posts on X is basic and untested.
- Passkeys, password filling and Chrome extensions don't work yet. Some sites that check for humans may refuse it.
- This is version 0.1. Please don't make it your only browser yet.

## Privacy

Haven has no server, no account and no analytics. Bookmarks, open tabs and recent site names stay on your Mac in `~/Library/Application Support/Haven`. A small log there notes crashes, pages that failed and why something was blocked, never which address was blocked. The tab bar and start page load site icons from the sites themselves, and Apple's built in warning for fraudulent sites is on.

## Haven inside Ardia

The folder `ardia/` puts the same filter into a copy of [Ardia](https://github.com/ardia-browser/ardia), a Chromium browser with extensions and profiles. It is an independent change, not made or endorsed by the Ardia team.

```sh
ardia/make.py /path/to/official/Ardia.app "/Applications/Ardia Haven.app"
```

- The filter runs beside Ardia's ad blocker, so turning the ad blocker off or trusting a site doesn't affect it.
- A second check sits in the app itself. If the extension is switched off, pages are still replaced.
- Tabs that use the Safari engine and private windows are covered too.
- The script only accepts an Ardia signed by its makers. It was tested with version 0.2.53 on an Apple silicon Mac. You need Rust with the `wasm32-unknown-unknown` target.
- Ardia's own updates are off in the copy, because they would remove the filter. Run the script again for each new version.

## Build it

You need macOS 14 or later, [Rust](https://rustup.rs) and Xcode's command line tools. It has only been tested on macOS 26 with Apple silicon.

```bash
git clone https://github.com/bluzeey/haven-browser
cd haven-browser
./build.sh           # makes dist/Haven.app
./build.sh install   # also puts it in Applications and opens it
cargo test --release # checks the blocker
```

| File | What it holds |
|---|---|
| `src/blocker.rs` | Every decision about addresses and searches, with tests |
| `ui/guard.js` | The check that runs inside each page |
| `src/main.rs` | Window, tabs, menus and downloads |
| `src/store.rs` | Bookmarks, open tabs and the log |
| `tools/` | Scripts that refresh the block lists |

To refresh the lists, download the raw lists named in `NOTICE.md`, run `tools/build_lists.py`, `tools/adrules` and `tools/clean_ads.py`, then build again.

## Help out

Reports of unsuitable sites that get through, or good sites that are blocked, are the most useful thing you can send. For an unsuitable site, please write only its domain name, with no links or pictures.

## Licence

[GPL 3.0](LICENSE). The block lists come from other projects, credited in [NOTICE.md](NOTICE.md).
