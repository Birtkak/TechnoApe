# soundcheck

Hears the game without ears, a sound card, a window or a GPU: plays the moments of `scenes.toml` through the game's own
mixer (`crates/client/src/audio.rs`) and measures how loud each sound is and what drowns out what. Works on Linux.

```
cargo build --manifest-path tools/soundcheck/Cargo.toml          # 3 minutes the first time (it needs the engine)
tools/soundcheck/target/debug/soundcheck data tools/soundcheck/scenes.toml /tmp/heard [scene]
python3 tools/soundcheck/measure.py /tmp/heard rows              # every row: loudness, pitch, shares low and high
python3 tools/soundcheck/measure.py /tmp/heard scenes [scene]    # every scene: each sound's loudness and (how far it stands out)
cargo test --manifest-path tools/soundcheck/Cargo.toml           # the client's sound tests, which else need Windows
```

`measure.py` needs numpy and scipy. `<out>/<scene>.wav` is what the speakers get, at the volumes the game ships with.
`the_old_rows_sound_as_before` fails on Linux on untouched code too (its number is Windows').

The gains in `scenes.toml` are copied by hand from the client's code: change them with it.

## Where things belong (2026-12-24)
In LUFS, as heard at the head: beds (breeze, cave, crickets) -45 to -30, footsteps some -38, one machine near -32 to -40,
an animal at ten metres -40, music -32, alarms -30 to -22, a big moment -11 or so and 10 to 20 over what it breaks into.
A long roar (engines from the seat) stays at -12, and the great storm of a gas planet, among the loudest places, at -13 with
thunder over it. A sound whose number in brackets is under -4 can't be made out.
