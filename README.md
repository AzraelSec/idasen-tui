# idasen-tui

`idasen-tui` is a Rust-based TUI (Text-based User Interface) tool designed to manage the Idasen sitting-standing desk by Ikea. With this tool, you can conveniently control your desk, including listing available Bluetooth devices, connecting to your Idasen desk, managing favorite positions, and viewing real-time height adjustments.

![Example screenshot](assets/screen.png)

## Features

> [!WARNING]
> `idasen-tui` is my first venture into Rust programming, and as such, it may not adhere to the best practices or standards of Rust development.

- **Bluetooth Device Management**: Easily list available Bluetooth devices and connect to your Idasen desk.
- **Favorite Positions Management**: Store your favorite desk positions (displayed in cm) and favorite device (via its MAC address) using a simple configuration file (`~/.idasen-tui.json`).
- **Real-time Height Display**: Monitor the height adjustments of your Idasen desk in real-time.

## Installation

1. Ensure you have Rust installed. If not, install it from [rustup.rs](https://rustup.rs/).
2. Clone this repository:
   ```
   git clone https://github.com/AzraelSec/idasen-tui.git
   ```
3. Navigate into the project directory:
   ```
   cd idasen-tui
   ```
4. Build the project:
   ```
   cargo build --release
   ```
5. Run the executable:
   ```
   ./target/release/idasen-tui
   ```

## Usage

Try the dashboard without Bluetooth with `cargo run -- --demo`. Demo mode simulates motion and keeps edits in memory. It always uses Nordic and never reads or writes your desk configuration.

Use `Tab` and `Shift+Tab` to cycle panels or jump directly with `1`, `2`, and `3`. Press `?` for help and `q` to quit outside the preset editor.

The **Desk** panel groups the current height and gauge. A colored bar and ▸ in the heading mark the focused panel. The Terminal palette uses open dividers and the same focus marker. Once connected, Devices collapses to a summary. Press `3` to expand it.

Below 70 columns or 18 rows, [Compact](assets/compact.png) shows the focused panel. At 44×12 it keeps the live height and gauge above presets or devices. Enlarge the terminal to return to the full dashboard.

In Presets, ▸ marks the selected row, ● the nearest preset within 1 mm of the measured height and ◇ the target. Changing the selection alone leaves the desk in place. [See a settled preset in demo mode](assets/settled.png).

**Press Space to stop movement from any panel.** Keep the desk's path clear. Preset moves time out after 60 seconds.

The desk may make up to two short corrections after stopping to get within 1 mm of the preset. If it misses, the warning shows the final height, target, and reason. A negative difference means the desk stopped below the target.

| Panel | Controls |
| --- | --- |
| 1 · Desk | Press `u` to move up or `d` to move down. The gauge marks current height with ● and target height with ◇. |
| 2 · Presets | Select with arrows or `j`/`k`. Enter starts movement. Use `a` to capture the current height, `e` to edit or Delete to request removal. |
| 3 · Devices | Press `r` to scan, select with arrows or `j`/`k` and press Enter to connect. Use `i` to show the address, `f` to toggle the startup default and `c` to retry the last desk or default after a disconnect. |

In the preset editor, Tab switches between name and height. Enter saves or confirms deletion and Esc cancels. Enter heights in centimeters from 62 to 127. The config stores hundredths of a centimeter.

## Configuration

`idasen-tui` utilizes a JSON configuration file located at `~/.idasen-tui.json`. Below is an example of the configuration structure:

```json
{
  "theme": "terminal",
  "predefined_mac": "XX:XX:XX:XX:XX:XX",
  "saved_positions":[
    {
      "name": "sitting",
      "height": 6691
    },
    {
      "name": "standing",
      "height": 10575
    }
  ]
}
```

- **theme** — Choose `terminal` (default, using your terminal background and ANSI colors), `nordic` or [`light`](assets/light.png). Restart the app to apply changes.
- **predefined_mac**: MAC address of the default Bluetooth device for your Idasen desk.
- **saved_positions**: Array containing favorite desk positions, where each position object consists of a name and corresponding height in tenths of a millimeter. For example, `6691` means 66.91 cm. Valid targets range from `6200` to `12700`.

> [!NOTE]
> On Windows, configuration file should be positioned in `C:\Users\<username>`

## Contributing

Contributions are welcome! If you have any ideas for new features, improvements, or bug fixes, feel free to open an issue or submit a pull request.

## Testing the interface

Run `cargo test` to compare the rendered dashboard with the text snapshots in `src/app/snapshots/`. After an intentional layout change, run `UPDATE_IDASEN_SNAPSHOTS=1 cargo test dashboard_layouts_match_snapshots`, inspect the snapshot diff and rerun `cargo test` without the variable. Use demo mode to check Nordic colors and motion.

## Credits

This project was made possible thanks to the following libraries:

- [**idasen**](https://github.com/aklajnert/idasen): A Rust library that provides abstractions for controlling the Idasen sitting-standing desk by Ikea.
- [**Ratatui**](https://ratatui.rs/): One of the most complete and feature-proof TUI library.
- [**tui-big-text**](https://github.com/joshka/tui-big-text): A crate a rust crate that renders large pixel text as a Ratatui widget using the glyphs from the font8x8 crate.

## License

This project is licensed under the MIT License. See the [LICENSE](LICENSE) file for details.
