# Block lists and libraries

Haven is licensed under GPL 3.0 (see `LICENSE`). It includes data made from these lists. Thank you to the people who keep them up to date.

| Source | Used for | Licence |
|---|---|---|
| [HaGeZi DNS blocklists](https://github.com/hagezi/dns-blocklists) | Proxies, Tor and sites not safe for work | GPL 3.0 |
| [OISD](https://github.com/sjhgvr/oisd) | Sites not safe for work | GPL 3.0 |
| [StevenBlack hosts](https://github.com/StevenBlack/hosts) | Sites not safe for work | MIT, Copyright (c) Steven Black |
| [EasyList](https://easylist.to/) | Ads | GPL 3.0 or later, or CC BY-SA 3.0 or later |

The site lists were merged and turned into hashes on 2026-12-30, so the app never holds a readable list of these sites. The ad rules were converted with Brave's [adblock-rust](https://github.com/brave/adblock-rust) (MPL 2.0), and rules naming such sites were removed. `tools/` holds the scripts for all of this.

The Rust libraries Haven uses are listed in `Cargo.lock` under their own licences.
