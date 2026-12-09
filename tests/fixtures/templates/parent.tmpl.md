---
params:
  - name = str
  - child = tmpl<greeting = str>
---
Welcome {{ name }}!
> {% include child with greeting = "Howdy" %}
