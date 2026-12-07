---
'splendid': minor
---

- The Splendid server can put every TV in Home Assistant over MQTT, like GlassHouse's bridge:
  set `SPLENDID_MQTT_HOST` and each TV appears by MQTT discovery with its settings, what is on
  screen, a list of its apps to open, the remote's keys and battery, its health, and whether it
  is connected. Changes from Home Assistant are checked as the server page's are; LG's service
  menu is never offered. TLS to the broker with `SPLENDID_MQTT_TLS` or `SPLENDID_MQTT_CA_FILE`.
