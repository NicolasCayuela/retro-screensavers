<img src="assets/logo.png" width="96" align="right" alt="">

# The screensavers from old computers are back

**13 classic screensavers for Windows 10 and 11, in one tiny `.exe`.** 3D Pipes, 3D Maze, Starfield, Mystify and the rest of the Windows 95, 98 and XP gang, rebuilt in Rust. And yes, the bouncing DVD logo.

They are real Windows screensavers, they fill every monitor, they run at up to 120 frames per second, and they [barely touch your CPU](#light-on-resources).

**[Download ClassicScreensavers.exe](https://github.com/NicolasCayuela/retro-screensavers/releases/latest/download/ClassicScreensavers.exe)**: one file under 1 MB, with nothing to install and no administrator rights.

| 3D Pipes | 3D Maze | 3D Flower Box |
|---|---|---|
| ![3D Pipes](assets/pipes3d.gif) | ![3D Maze](assets/maze3d.gif) | ![3D Flower Box](assets/flower3d.gif) |
| **3D Flying Objects** | **3D Text** | **Starfield** |
| ![3D Flying Objects](assets/flying3d.gif) | ![3D Text](assets/text3d.gif) | ![Starfield](assets/starfield.gif) |
| **Flying Windows** | **Mystify** | **Beziers** |
| ![Flying Windows](assets/flywin.gif) | ![Mystify](assets/mystify.gif) | ![Beziers](assets/beziers.gif) |
| **Marquee** | **Jumping Logo** | **DVD Logo** |
| ![Marquee](assets/marquee.gif) | ![Jumping Logo](assets/logo.gif) | ![DVD Logo](assets/dvd.gif) |

The 13th, **My Pictures**, is a slideshow of your own pictures.

## Get started

Open `ClassicScreensavers.exe`, choose a screensaver and click **Apply**. The program is not signed, so Windows may show a warning the first time.

![Settings window](assets/settings.png)

**When locked** starts the screensaver right after Win+L, then puts the PC to sleep after 3 hours (or 1 to 12, as you choose).

## Light on resources

Measured full screen at 1920x1080 on a laptop with an Intel Core 7 150U:

| Screensaver | CPU (whole processor) | Memory |
|---|---|---|
| Jumping Logo, My Pictures (between changes) | below 0.1% | 11-12 MB |
| 3D Pipes, Marquee | 0.1% or less | 10-14 MB |
| DVD Logo | 0.4% | 11 MB |
| Starfield | 0.6% | 10 MB |
| Mystify, Beziers, Flying Windows | 1.2-1.5% | 10 MB |
| 3D Text, 3D Maze, 3D Flower Box, 3D Flying Objects | 1.5-2.3% | 8-12 MB |
| Waiting for Win+L in the background (optional) | no CPU time in 10 s | 2 MB |

Only the parts of the picture that change are redrawn, nothing is drawn while the display is off, and there is no 3D engine or framework to load: just one small native program.

## Uninstall

Turn off **When locked** and click **Apply**, then do the same with **None**. Delete the program, `%LOCALAPPDATA%\win-screensavers` and `%APPDATA%\win-screensavers`.

## Build from source

With the [Rust toolchain](https://rustup.rs) (MSVC), run `./scripts/build-scr.ps1`. The result is in `dist`. If it fails with `LNK1104`, set `CARGO_TARGET_DIR` to a shorter path.

## License

[MIT](LICENSE). Not affiliated with Microsoft; no original code, logos or textures are included. Thanks to [SspipesSharp](https://github.com/RussDev7/SspipesSharp) and [Windows-95-3D-Maze-Screensaver](https://github.com/ibid-11962/Windows-95-3D-Maze-Screensaver) for the reference on 3D Pipes and 3D Maze.
