//! Command-line verbs. Useful for scripts and for checking the app's own
//! backend without a window — which is also how it gets tested on hardware.

use crate::proto::{dock, effects, pad};

pub fn run(args: &[String]) -> Result<(), String> {
    let (group, verb) = match args {
        [] => return Err(usage()),
        [g] => (g.as_str(), "show"),
        [g, v, ..] => (g.as_str(), v.as_str()),
    };
    match (group, verb) {
        ("devices", _) => {
            for n in crate::hid::list_flydigi()? {
                println!(
                    "{}\t{:04x}:{:04x}\tusage_page={:#06x}\tinterface={}\t{}",
                    n.path, n.vendor_id, n.product_id, n.usage_page, n.interface, n.product
                );
            }
            Ok(())
        }
        ("pad", "status") => {
            let p = pad::PadHandle::open()?;
            let st = p.status()?;
            println!("path      {}", p.path());
            println!("firmware  {}", if st.firmware.is_empty() { "—" } else { &st.firmware });
            println!("battery   {}/6{}", st.battery, if st.charging { " (charging)" } else { "" });
            Ok(())
        }
        ("pad", "xinput") => {
            let p = pad::PadHandle::open()?;
            p.assert_xinput()?;
            println!("XInput mode asserted");
            Ok(())
        }
        ("pad", "rumble") => {
            let nums: Vec<u8> = args[2..]
                .iter()
                .filter_map(|s| s.parse().ok())
                .collect();
            let [l, r, tl, tr] = match nums[..] {
                [l, r, tl, tr] => [l, r, tl, tr],
                _ => return Err("usage: flyhub pad rumble <gripL> <gripR> <trigL> <trigR>".into()),
            };
            let p = pad::PadHandle::open()?;
            p.rumble(l, r, tl, tr)?;
            std::thread::sleep(std::time::Duration::from_millis(700));
            p.rumble(0, 0, 0, 0)?;
            println!("sent {l} {r} {tl} {tr}");
            Ok(())
        }
        ("dock", "show") | ("dock", "info") => {
            let d = dock::DockHandle::open()?;
            let info = d.full_info()?;
            println!("path              {}", d.path());
            println!("product           {}", info.product);
            println!("device type       {}", info.device_type);
            println!("firmware          {}", info.firmware.as_deref().unwrap_or("—"));
            println!("uid               {}", info.uid);
            println!("nickname          {}", info.nickname.as_deref().unwrap_or("—"));
            println!("power display     {}", info.show_animation_when_charging);
            println!("lighting sync     {}", info.led_sync);
            println!("sleep w/ charging {}", info.sleep_when_charging);
            println!("close w/ system   {}", info.close_with_system);
            let led = d.read_led()?;
            println!(
                "lighting          {} brightness={} period={} direction={} colours={}",
                led.mode_name,
                led.brightness,
                led.period,
                led.direction,
                led.colours.len()
            );
            if let Some(st) = d.read_status()? {
                println!(
                    "docked            charging={} level={}/6",
                    st.charging, st.level
                );
            }
            Ok(())
        }
        ("dock", "switch") => {
            let [name, value] = match &args[2..] {
                [n, v] => [n.as_str(), v.as_str()],
                _ => return Err("usage: flyhub dock switch <name> on|off".into()),
            };
            let on = matches!(value, "on" | "1" | "true");
            let d = dock::DockHandle::open()?;
            match name {
                "power-display" | "power_display" => d.set_power_display(on)?,
                "led-sync" | "led_sync" => d.set_led_sync(on)?,
                "sleep-when-charging" | "sleep_when_charging" => d.set_sleep_when_charging(on)?,
                "close-with-system" | "close_with_system" => d.set_close_with_system(on)?,
                other => return Err(format!("unknown switch {other}")),
            }
            println!("{name}: {}", if on { "on" } else { "off" });
            Ok(())
        }
        ("dock", "light") => {
            let mode = args.get(2).map(String::as_str).unwrap_or("pulse");
            let mode_id = dock::mode_from_name(mode).ok_or_else(|| format!("unknown mode {mode}"))?;
            let brightness: u8 = args
                .get(3)
                .and_then(|s| s.parse().ok())
                .unwrap_or(70);
            let period: u8 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(2);
            let (default_period, default_colours, default_dir) = dock::mode_defaults(mode_id);
            let _ = default_period;
            let mut frames = effects::generate(mode_id, &default_colours, default_dir)?;
            effects::apply_spark_floor(&mut frames, 32);
            let d = dock::DockHandle::open()?;
            let n = d.write_led_config(
                mode_id,
                brightness.clamp(1, 100),
                period,
                default_dir,
                &default_colours,
                &frames,
                true,
            )?;
            println!("{mode}: {n} packets");
            Ok(())
        }
        ("dock", "off") => {
            let d = dock::DockHandle::open()?;
            d.write_led_config(
                dock::MODE_CLOSE,
                1,
                3,
                0,
                &[],
                &effects::close_frames(&[]),
                false,
            )?;
            println!("light off");
            Ok(())
        }
        ("dock", "cat") => {
            let d = dock::DockHandle::open()?;
            let raw = effects::cat_frames(effects::CAT_LOOP * 4);
            let frames = effects::encode_frames(&raw);
            let n = d.write_led_config(
                dock::MODE_CUSTOM,
                90,
                3,
                0,
                &[],
                &frames,
                false,
            )?;
            println!("cat: {n} packets");
            Ok(())
        }
        ("dock", "clock") => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            // Local time without a timezone crate: the offset comes from the OS.
            let secs = now as i64 + local_offset_secs();
            let hours = ((secs / 3600) % 24) as u8;
            let minutes = ((secs / 60) % 60) as u8;
            let d = dock::DockHandle::open()?;
            let frames = effects::encode_frames(&effects::clock_frames(hours, minutes));
            let n = d.write_led_config(dock::MODE_CUSTOM, 80, 1, 0, &[], &frames, false)?;
            println!("clock {hours:02}:{minutes:02}: {n} packets");
            Ok(())
        }
        ("engine", _) => {
            crate::engine::daemon::run_service()?;
            Ok(())
        }
        ("--engine-status", _) | ("engine-status", _) => {
            match crate::engine::daemon::stats() {
                Ok(st) => {
                    println!("running {}", st.running);
                    println!("platform {}", st.platform);
                    println!("enabled {}", st.enabled);
                    println!("source {}", st.stats.source);
                    println!("source_ok {}", st.stats.source_ok);
                    println!("frames {}", st.stats.frames);
                    println!("events {}", st.stats.events);
                    if let Some(e) = st.stats.last_error {
                        println!("last_error {e}");
                    }
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        _ => Err(usage()),
    }
}

#[cfg(unix)]
fn local_offset_secs() -> i64 {
    // `date +%z` is the portable answer without pulling in a time crate.
    std::process::Command::new("date")
        .arg("+%z")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            let s = s.trim();
            if s.len() < 5 {
                return None;
            }
            let sign = if s.starts_with('-') { -1 } else { 1 };
            let hours: i64 = s[1..3].parse().ok()?;
            let minutes: i64 = s[3..5].parse().ok()?;
            Some(sign * (hours * 3600 + minutes * 60))
        })
        .unwrap_or(0)
}

#[cfg(not(unix))]
fn local_offset_secs() -> i64 {
    use std::time::SystemTime;
    let _ = SystemTime::now();
    0
}

fn usage() -> String {
    "FlyHub — Flydigi controller and dock companion

  flyhub                      open the window
  flyhub --engine             run the trigger engine service (Linux, root)
  flyhub devices              list Flydigi devices
  flyhub pad status           firmware, battery
  flyhub pad xinput           assert XInput mode
  flyhub pad rumble <gl> <gr> <tl> <tr>
  flyhub dock show            identity, switches, lighting, charge
  flyhub dock switch <name> on|off
  flyhub dock light <mode> [brightness] [period]
  flyhub dock off | cat | clock"
        .to_string()
}
