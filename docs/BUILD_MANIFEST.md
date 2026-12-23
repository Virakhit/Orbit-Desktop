# Local build manifest · 23 December 2026

Windows x64 MSVC, Rust 1.100.1, MIT. Working tree based on `680df5b2e7088e8910b7adfbbe7b78fc6e54efeb` on master. This records changes relative to HEAD including staged and unstaged edits. The index changed during integration. Use the working files to reproduce this build. No commit, push, signing or publication by the integration agent.

- Executable at `%LOCALAPPDATA%\OrbitDesktop\integration\release\orbit-desktop.exe` · 2,828,800 bytes · SHA-256 `285fc9cfe177e93ad2c70aed76b72819db6ad8388634ff6edb881965ce8c7899`
- Unchanged Cargo.lock · SHA-256 `6b41bdf579cd9ae1a2d395a6c4defc2adcf0dc0988e34955a515f9c2c43c0700`
- Unchanged REQUIREMENTS.md · SHA-256 `3f38938b247258c7ded3bdcec1e3ed5fedae77687353c0c399a5de0f9468f5b5`
- [Build and safe setup](../README.md) · [Evidence and reproduction](ACCEPTANCE.md) · [Traceability](REQUIREMENT_STATUS.md) · [Licenses](DEPENDENCIES.md)

## 24 changed files

SHA-256 over working file bytes, including local line endings. The manifest omits its own digest.

| Change | File | SHA-256 |
|---|---|---|
| Modified | [Cargo.toml](../Cargo.toml) | `0c42996845907f4f936d632cca20e57097f9286a590850ed9be2e57e995dd9fd` |
| Modified | [README.md](../README.md) | `414448d5935f41094a706c20e87e886d9a77f1d3ac89a01b1447fdd220b1364c` |
| Modified | [docs/ACCEPTANCE.md](../docs/ACCEPTANCE.md) | `50bb0e1de72313ec5fbc286b5075f2c034cd07519e8ca19484f057349270fad9` |
| Added | [docs/BUILD_MANIFEST.md](../docs/BUILD_MANIFEST.md) | — |
| Added | [docs/DEPENDENCIES.md](../docs/DEPENDENCIES.md) | `c7944e2be2be1a997ef953a7e00c951647d67093f1ef6d01f53128d64dbed166` |
| Added | [docs/PROVIDERS.md](../docs/PROVIDERS.md) | `852db31e923aea4467c5c4910fa3ce3121fc5c304aeb0fc6f2ed6b0cdca17bbf` |
| Added | [docs/REQUIREMENT_STATUS.md](../docs/REQUIREMENT_STATUS.md) | `8a287f0ddec552147a835b2bae2df31c7a064480ab277d36549ba4a157a901f5` |
| Modified | [docs/TEST_PLAN.md](../docs/TEST_PLAN.md) | `c84492a2f022ece78aaa674f5461e0fd36396b4fa478f3cfc9f24ae1511812db` |
| Added | [fixtures/windows-lab.mjs](../fixtures/windows-lab.mjs) | `2fe3a46c54c472f87da51fead0747eb0b1a8fc4b7d138259630dbe851b703e91` |
| Added | [src/desktop/agent.rs](../src/desktop/agent.rs) | `03dae92015dedab59c05eeee0b9fbb200e3a201d43b21aeae643fe9294589fe2` |
| Added | [src/desktop/control.rs](../src/desktop/control.rs) | `0ec1da85608baac909dcdf025fc9f035ce04496a48c14da6ad711a9b7eca8dc1` |
| Added | [src/desktop/emergency.rs](../src/desktop/emergency.rs) | `2651dcdc77cd968bf363afa0b1c801c2a7f536711412626b7df5bedfb661eb55` |
| Added | [src/desktop/interactive.rs](../src/desktop/interactive.rs) | `d0fbf5e4f294d4f3400dca442a17f34b21e3f5aae9542bd5bb3d3bab987cf05d` |
| Added | [src/desktop/marks.rs](../src/desktop/marks.rs) | `136b274dca23e7060e28a6ccb8097135385ed910004d9ed348771cde3fc92ada` |
| Modified | [src/desktop/mod.rs](../src/desktop/mod.rs) | `8b16f5641a5b3ed73375bdb1e41f9dcd285e6fa3ad30424e72078a31eb630ad1` |
| Modified | [src/desktop/model.rs](../src/desktop/model.rs) | `16ae67042620b7e7a8df69f99ff5604bac532747597a5bac0a027a3ccb90bfbe` |
| Modified | [src/desktop/native.rs](../src/desktop/native.rs) | `d65e96b53009b593d84e60ae186831e1214ef8accb63c1bd01eb5c250c126b59` |
| Added | [src/desktop/notepad.rs](../src/desktop/notepad.rs) | `a8701502bb26ff4e1ec18122cf8c42f45d7a349d9d15f6e8096570e338e1eea4` |
| Added | [src/desktop/services.rs](../src/desktop/services.rs) | `15cb91270fc3ef058441f3e25d8be243fd9683508d38972c441c22ce2831e1bc` |
| Added | [src/desktop/session.rs](../src/desktop/session.rs) | `88e3257a7f90600c8b042a00433f9f81b8c6dfe64e5cfe4641e9726d4f4ca649` |
| Modified | [src/desktop/settings.rs](../src/desktop/settings.rs) | `5cb8845c30fff093b74efc7a2d77db4885a151595ca082dfe1e72ae65d85b7b6` |
| Modified | [src/desktop/ui.rs](../src/desktop/ui.rs) | `4d7ab72f74066ab4dccab88a75ab2ce5c5cd6559c20062e636b8d99f9a15f03f` |
| Added | [src/desktop/voice.rs](../src/desktop/voice.rs) | `fdca2c7900d94cc1387669b6ab0e97368df5fba4c8d8fa335820de8633cca9d6` |
| Modified | [src/desktop/worker.rs](../src/desktop/worker.rs) | `b3a28132d58f3d6ae45ab80b1f78bd9f7ffdfcc0a4f474f28537cad9483daa5e` |
