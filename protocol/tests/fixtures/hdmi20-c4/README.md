# HDMI status samples from an LG C4

`/proc/lg/hdmi20/port<n>/status` as an LG OLED C4 (webOS 9) wrote it, with sources on its
inputs: 4K 120 Hz over FRL, 2160p and 1080p (8, 10 and 12 bit) over TMDS, a source asleep and
empty ports. Test data for `protocol/src/metrics.rs`.

From [GlassHouse](https://github.com/rorygallagher2024/glasshouse) `test/fixtures/hdmi20-c4/`,
MIT licence, copyright Rory Gallagher ([licenses/GLASSHOUSE-MIT.txt](../../../../licenses/GLASSHOUSE-MIT.txt)).
