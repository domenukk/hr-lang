---
params:
  - memo_num = str
  - from = str
  - to = str
  - subject = str
  - body = str
---

╔══════════════════════════════════════════════╗
║  📝 INTEROFFICE MEMORANDUM #{{ memo_num }}
╟──────────────────────────────────────────────╢
║  FROM: {{ from }}
║  TO:   {{ to }}
║  RE:   {{ subject }}
╟──────────────────────────────────────────────╢
║  {{ body }}
╟──────────────────────────────────────────────╢
║  This memo is confidential and intended
║  solely for the addressee(s) named above.
╚══════════════════════════════════════════════╝
