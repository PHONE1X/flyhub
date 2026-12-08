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
            println!(
                "battery   {}/6  ~{}%{}",
                st.battery,
                st.percent,
                if st.charging { " (charging)" } else { "" }
            );
            Ok(())
        }
        ("pad", "xinput") => {
            let p = pad::PadHandle::open()?;
            p.assert_xinput()?;
            println!("XInput mode asserted");
            Ok(())
        }
        ("pad", "light") => {
            let sub = args.get(2).map(String::as_str).unwrap_or("show");
            match sub {
                "show" => {
                    let lit = crate::service::read_pad_led()?;
                    println!("brightness {}", lit.brightness);
                    println!("mode       {}", lit.mode);
                    println!("leds       {}", lit.led_count);
                    println!("frames     {}", lit.frames.len());
                    println!("grip_sync  {}", lit.grip_sync);
                    println!("is_off     {}", lit.is_off());
                    Ok(())
                }
                "off" => {
                    crate::service::write_pad_led(&crate::proto::padled::PadLighting::off())?;
                    println!("pad light off");
                    Ok(())
                }
                other => Err(format!("unknown light verb {other}: show | off")),
            }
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
        ("gyro", verb) => {
            let pad = pad::PadHandle::open()?;
            match verb {
                "watch" => {
                    let _guard = pad.hold_raw_data();
                    println!("watch: press buttons (6 s), printing every change");
                    let mut last = (0u8, 0u8, 0u8, 0u8, 0u8);
                    let start = std::time::Instant::now();
                    while start.elapsed().as_secs_f32() < 6.0 {
                        if let Some(i) = pad.read_input(100)? {
                            let cur = (i.buttons, i.buttons2, i.extra, i.extra2, i.dpad);
                            if cur != last {
                                println!("  b={:02x} b2={:02x} extra={:02x} extra2={:02x} dpad={} trig {} {}",
                                    i.buttons, i.buttons2, i.extra, i.extra2, i.dpad, i.left_trigger, i.right_trigger);
                                last = cur;
                            }
                        }
                    }
                    Ok(())
                }
                "probe" => {
                    // The guard restores XInput on every exit path, including an
                    // early return or a panic.
                    let _guard = pad.hold_raw_data();
                    println!("raw data on, reading 2 s of motion...");
                    let mut n = 0;
                    let mut last = None;
                    let start = std::time::Instant::now();
                    while start.elapsed().as_secs_f32() < 2.0 {
                        if let Some(input) = pad.read_input(100)? {
                            n += 1;
                            last = Some(input);
                        }
                    }
                    println!("reports: {n}");
                    if let Some(input) = last {
                        println!(
                            "gyro  {} {} {}",
                            input.sample.gyro[0], input.sample.gyro[1], input.sample.gyro[2]
                        );
                        println!(
                            "accel {} {} {}",
                            input.sample.accel[0], input.sample.accel[1], input.sample.accel[2]
                        );
                        println!(
                            "triggers L{} R{}  buttons {:02x} {:02x} extra {:02x} {:02x} dpad {}",
                            input.left_trigger, input.right_trigger,
                            input.buttons, input.buttons2, input.extra, input.extra2,
                            input.dpad
                        );
                    } else {
                        println!("no motion reports — the pad answered test mode but sent nothing");
                    }
                    Ok(())
                }
                "dsu" => {
                    // A DSU server listens on 26760 and answers whoever asks. A
                    // client sends a version request from an ephemeral port and
                    // listens there, so the reply goes to the datagram's source —
                    // never back to our own port.
                    let _guard = pad.hold_raw_data();
                    let socket = std::net::UdpSocket::bind("0.0.0.0:26760")
                        .map_err(|e| format!("bind 26760: {e}"))?;
                    socket.set_nonblocking(true).ok();
                    println!("DSU listening on 26760 for 12 s");
                    let start = std::time::Instant::now();
                    let mut sent = 0u64;
                    let mut clients: Vec<std::net::SocketAddr> = Vec::new();
                    let mut buf = [0u8; 256];
                    while start.elapsed().as_secs_f32() < 12.0 {
                        while let Ok((n, addr)) = socket.recv_from(&mut buf) {
                            if n >= 4 && &buf[..4] == b"DSUS" {
                                if !clients.contains(&addr) {
                                    clients.push(addr);
                                    println!("client {addr}");
                                }
                                let _ = socket
                                    .send_to(&crate::proto::motion::dsu_version_packet(), addr);
                                let _ = socket
                                    .send_to(&crate::proto::motion::dsu_ports_packet(), addr);
                            }
                        }
                        if let Some(input) = pad.read_input(20)? {
                            let (gyro, accel) = crate::proto::motion::to_dsu(
                                input.sample,
                                &crate::proto::motion::MotionSettings { enabled: true, ..Default::default() },
                                &crate::proto::motion::Sample::default(),
                            );
                            let packet = crate::proto::motion::dsu_data_packet(gyro, accel, true);
                            for client in &clients {
                                let _ = socket.send_to(&packet, client);
                                sent += 1;
                            }
                        }
                    }
                    println!("sent {sent} packets to {} client(s)", clients.len());
                    Ok(())
                }
                other => Err(format!("unknown gyro verb {other}; try probe or dsu")),
            }
        }
        ("type", _) => {
            let key = args.get(2).cloned().unwrap_or_else(|| "f1".to_string());
            let mut out = crate::output_open()?;
            // Give udev a moment to publish the node, then report it, so a live
            // check can point evtest at the right device.
            std::thread::sleep(std::time::Duration::from_millis(400));
            #[cfg(target_os = "linux")]
            if let Some(node) = find_flyhub_kbd() {
                println!("keyboard node: {node}");
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
            crate::output_fire(&mut out, &key)?;
            println!("typed {key}");
            Ok(())
        }
        ("service-run", _) => {
            let remap: crate::proto::remap::RemapSettings = std::fs::read_to_string(
                dirs_config().join("remap.json"),
            )
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
            let mut out = crate::output_open()?;
            std::thread::sleep(std::time::Duration::from_millis(400));
            #[cfg(target_os = "linux")]
            if let Some(node) = find_flyhub_kbd() {
                println!("keyboard node: {node}");
            }
            #[cfg(target_os = "linux")]
            match crate::input::EvdevPad::open_verbose() {
                (Some(_), _) => println!("pad node: ok"),
                (None, notes) => println!("pad node FAILED: {notes:?}"),
            }
            #[cfg(not(target_os = "linux"))]
            match crate::input::EvdevPad::open() {
                Ok(_) => println!("pad: XInput ok"),
                Err(e) => println!("pad FAILED: {e}"),
            }
            let sink: Box<dyn crate::output::Sink + Send> = Box::new(out);
            let service = crate::service::PadService::start(remap, sink);
            println!("service running: press buttons (10 s)");
            std::thread::sleep(std::time::Duration::from_secs(10));
            let st = service.status();
            println!("events {} actions {} error {:?}", st.events, st.actions, st.last_error);
            println!("last: {:?}", st.last_action);
            let live = service.live();
            println!("held: {:?}", live.held);
            service.stop();
            Ok(())
        }
        ("profiles", verb) => {
            let pad = pad::PadHandle::open()?;
            match verb {
                "list" | "show" => {
                    let active = pad.active_profile()?;
                    println!("active profile: {active}");
                    for slot in 0..crate::proto::profile::SLOTS as u8 {
                        match pad.read_profile(slot) {
                            Ok(blob) => {
                                let p = crate::proto::profile::Profile::from_blob(slot as usize, blob)?;
                                let custom = p.keys().iter()
                                    .filter(|k| k.target != crate::proto::profile::TARGET_NONE)
                                    .count();
                                println!("  [{slot}] {:20} v{}  {} remapped keys",
                                         format!("\"{}\"", p.title), p.writes, custom);
                            }
                            Err(e) => println!("  [{slot}] error: {e}"),
                        }
                    }
                    Ok(())
                }
                "keys" => {
                    let slot: u8 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
                    let blob = pad.read_profile(slot)?;
                    let p = crate::proto::profile::Profile::from_blob(slot as usize, blob)?;
                    for k in p.keys() {
                        let name = crate::proto::profile::SLOT_NAMES[k.slot];
                        if k.target != crate::proto::profile::TARGET_NONE {
                            println!("  {name:10} -> {:<12} ({})",
                                     crate::proto::profile::target_name(k.target), k.target);
                        }
                    }
                    Ok(())
                }
                "backup" => {
                    let mut all = Vec::new();
                    for slot in 0..crate::proto::profile::SLOTS as u8 {
                        let blob = pad.read_profile(slot)?;
                        all.push(crate::proto::profile::Profile::from_blob(slot as usize, blob)?);
                    }
                    let json = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
                    let dir = std::path::PathBuf::from(
                        std::env::var("HOME").unwrap_or_else(|_| ".".into()))
                        .join("WORKSPACE/tmp-agent/vader5-backup");
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    let file = dir.join(format!("profiles-cli-{}.json", now_stamp()));
                    std::fs::write(&file, json).map_err(|e| e.to_string())?;
                    println!("saved {}", file.display());
                    Ok(())
                }
                other => Err(format!("unknown profiles verb {other}: list | keys <slot> | backup")),
            }
        }
        ("sleep", verb) => {
            let pad = pad::PadHandle::open()?;
            match verb {
                "off" => {
                    let v = pad.set_sleep_time(0)?;
                    println!("sleep disabled (pad echoed {v})");
                    Ok(())
                }
                "set" => {
                    let v: u8 = args.get(2).and_then(|s| s.parse().ok())
                        .ok_or("usage: flyhub sleep set <0-255>")?;
                    println!("sleep -> {}", pad.set_sleep_time(v)?);
                    Ok(())
                }
                other => Err(format!("unknown sleep verb {other}: off | set <n>")),
            }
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
  flyhub gyro probe           raw data on, print one motion sample
  flyhub gyro watch           print every button change for 6 s
  flyhub gyro dsu             serve DSU on 26760 for 10 s
  flyhub pad status           firmware, battery
  flyhub pad xinput           assert XInput mode
  flyhub pad rumble <gl> <gr> <tl> <tr>
  flyhub dock show            identity, switches, lighting, charge
  flyhub dock switch <name> on|off
  flyhub dock light <mode> [brightness] [period]
  flyhub dock off | cat | clock"
        .to_string()
}


/// The event node of the virtual keyboard, read out of /proc.
#[cfg(target_os = "linux")]
fn find_flyhub_kbd() -> Option<String> {
    let content = std::fs::read_to_string("/proc/bus/input/devices").ok()?;
    for block in content.split("\n\n") {
        if !block.contains("FlyHub virtual keyboard") {
            continue;
        }
        for line in block.lines() {
            if let Some(handlers) = line.strip_prefix("H: Handlers=") {
                for token in handlers.split_whitespace() {
                    if token.starts_with("event") {
                        return Some(format!("/dev/input/{token}"));
                    }
                }
            }
        }
    }
    None
}


fn dirs_config() -> std::path::PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            std::path::PathBuf::from(home).join(".config")
        });
    base.join("flyhub")
}


fn now_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}
