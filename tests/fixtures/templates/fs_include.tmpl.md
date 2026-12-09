---
params:
  - title = str
---
=== {{ title }} ===
{% include child.tmpl.md with greeting = "Hey" %}
