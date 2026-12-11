---
'splendid': patch
---

- Choosing Splendid as Home in the setup no longer starts the setup again from the language: every
  answer is kept, and the setup carries on in Home after that step. A setup left unfinished opens
  again where it was.
- The setup's privacy step (unwanted apps, what LG collects, LG's ad servers) now comes after
  Splendid as Home, so a first setup asks it once Splendid is Home and the root helper runs.
- Splendid made Home from Splendid opened as an app hands its settings over to Home, even where
  the TV keeps the app's files apart (LG's jail); Home's own older settings are kept beside them.
