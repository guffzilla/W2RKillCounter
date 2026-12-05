# W2R Kill Counter

**Unit Veterancy** is a cosmetic plugin for Warcraft II Remastered. Select one living unit to see its rank badge and kills above **Armor** in the unit panel. The badge sits to the left of the centered rank and kill count.

| Confirmed kills | Rank | Badge |
| ---: | --- | --- |
| 0 | Recruit | One copper chevron |
| 1–2 | Soldier | Two silver chevrons |
| 3–5 | Veteran | Three gold chevrons |
| 6+ | Elite | A gold crown and three chevrons |

The readout supports single-player, multiplayer, observer mode, and replay playback. In a live game, you can inspect your own units and visible enemy units, including computer-controlled units. Groups, buildings, and neutral units are excluded. The plugin changes only your display. It sends no kill data over the network, and other players can join without it.

## Requirements

- Warcraft II Remastered game build **1.0.2.2818**
- [W2R Mod Loader](https://github.com/hastinbe/w2r-mod-loader-releases) core **2.15.2** or newer
- For building from source, Rust **1.85** or newer with the 32-bit Windows target and the Visual Studio C++ build tools

## Build the install package

Run these commands in PowerShell from the repository root. The example builds version **0.2.9**. The package name is read from the manifest so the same commands work for later versions.

```powershell
rustup target add i686-pc-windows-msvc
cargo build --locked --release --target i686-pc-windows-msvc

$version = (Get-Content plugin.json -Raw | ConvertFrom-Json).version
New-Item -ItemType Directory -Path dist -Force | Out-Null
Compress-Archive -LiteralPath @(
    'plugin.json',
    'target/i686-pc-windows-msvc/release/w2r_unit_veterancy.dll',
    'README.md',
    'LICENSE'
) -DestinationPath "dist/w2r-unit-veterancy-$version.zip" -Force
```

Close the game. In the W2R Mod Loader settings, enable **Allow native plugins (DLLs) from files**. Go to **Installed → Install from file**, select the ZIP, and review the requested capabilities. Enable **Unit Veterancy** and launch the game normally through Battle.net.

## How it works

1. **Attribute the killing blow.** War2's kill-credit routine supplies a player and a victim. The plugin observes the surrounding damage call to identify the attacker. When the two calls agree on the victim, the plugin adds one kill to that attacker. It skips buildings, neutral victims, same-owner casualties, and deaths without a matching attacker.
2. **Track the unit for the match.** Counters live in memory, keyed by unit and owner. Unit creation clears records for recycled unit slots. Starting a new match or replay clears the previous counts. A replay rebuilds counts from the combat events the game plays back.
3. **Draw the readout.** The plugin identifies the unit shown in War2's single-unit panel and confirms that its creation serial appears in the SDK's visibility-filtered unit list. It draws the 12-pixel badge and caption using War2's own HUD renderer. The build embeds the badges from [the source artwork](assets/rank-icons.png).

The loader permissions are `game.read`, for visible unit data, and `hooks.raw`, for the build-specific combat and HUD hooks. Hooks call through to War2's original functions. The manifest declares `affects_simulation: false`. The plugin uses the [W2R SDK](https://github.com/hastinbe/w2r-sdk) pinned in `Cargo.lock`. The HUD layout reference is [wc2r-plus](https://github.com/Luxray997/wc2r-plus/blob/main/src/target/struct_offsets.h).

## Test and troubleshoot

```powershell
cargo test --locked
cargo test --locked --target i686-pc-windows-msvc
cargo clippy --locked --target i686-pc-windows-msvc --all-targets -- -D warnings
```

For an in-game check, select one Footman or Grunt, land a killing blow, and look for `Soldier  1 kill` above Armor. Check a spellcaster to make sure Magic stays readable. Select another unit and verify it has its own count. Check a visible computer-controlled unit and repeat in a multiplayer match and a replay. Check Classic and HD for spacing. Live multiplayer and replay kill attribution are still pending in-game validation.

If the readout is missing, look for `Unit Veterancy ready` or an error mentioning `w2r-unit-veterancy` in `%USERPROFILE%\Saved Games\Warcraft2Remastered\w2r\logs\w2r.log`. A supported game build and both capabilities are required.

## License

[MIT](LICENSE).
