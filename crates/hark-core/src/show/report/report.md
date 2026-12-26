{% block header %}# {{ title }}

As of {{ day }}{% if since %}, compared with {{ since }}{% endif %}

{% endblock header %}{% block milestones %}## Milestones

{% if milestones %}| Milestone | Done | Due | Likely done |{% if since %} At {{ since }} |{% endif %}
| --- | --- | --- | --- |{% if since %} --- |{% endif %}
{% for m in milestones %}| {{ m.title }}{% if m.owner %} ({{ m.owner }}){% endif %} | {% if m.work > 0 %}{{ m.done }} of {{ m.work }}{% endif %} | {% if m.due %}{{ m.due }}{% if m.was_due and m.was_due != m.due %} (was {{ m.was_due }}){% endif %}{% endif %} | {% if m.finished %}finished {{ m.finished }}{% else %}{% if m.likely %}{{ m.likely }}{% else %}no date yet{% endif %}{% if m.days_late %}, **{{ m.days_late }} day{{ m.days_late | pluralize }} late**{% elif m.late %}, **late**{% endif %}{% endif %} |{% if since %} {% if not m.was_there %}new{% elif m.was_likely %}{{ m.was_likely }}{% else %}no date{% endif %} |{% endif %}
{% endfor %}
{% for m in milestones %}{% if m.why %}{{ m.title }}:

{% for why in m.why %}- {{ why }}
{% endfor %}
{% endif %}{% endfor %}{% else %}No milestone is open.

{% endif %}{% endblock milestones %}{% block finished %}{% if since %}## Finished since {{ since }}

{% for f in finished %}- {{ f.title }}{% if f.day %}, {{ f.day }}{% endif %}{% if f.milestone %} ({{ f.milestone }}){% endif %}
{% else %}Nothing yet.
{% endfor %}
{% endif %}{% endblock finished %}{% block decisions %}{% if decisions %}## Decisions to make

{% for d in decisions %}- {{ d.title }}{% if d.holds_up > 0 %}, holds up {{ d.holds_up }} item{{ d.holds_up | pluralize }}{% endif %}{% if d.due %}, due {{ d.due }}{% endif %}{% if d.owner %}, {{ d.owner }}{% endif %}
{% endfor %}
{% endif %}{% endblock decisions %}{% block waits %}{% if waits %}## Waiting and on hold

{% for w in waits %}- {% if w.kind == "hold" %}On hold: {% endif %}{% if w.url %}[{{ w.what }}](<{{ w.url | replace(from="<", to="%3C") | replace(from=">", to="%3E") | safe }}>){% else %}{{ w.what }}{% endif %}, for {{ w.title }}{% if w.since %}, since {{ w.since }}{% endif %}{% if w.until %}, {% if w.kind == "hold" %}until{% else %}expected{% endif %} {{ w.until }}{% if w.late %}, **late**{% endif %}{% endif %}{% if w.ask %}, ask {{ w.ask | join(sep=", ") }}{% endif %}
{% endfor %}
{% endif %}{% endblock waits %}{% block footer %}{% endblock footer %}
