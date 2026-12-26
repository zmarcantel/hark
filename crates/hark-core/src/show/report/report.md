{% block header %}# {{ title }}

{% if title != project %}{{ project }}: status{% else %}Status{% endif %} {% if until and until != day %}at {{ until | day }}, {% else %}on {% endif %}{{ day | day(full=true) }}{% if since %}, compared with {{ since | day }}{% if since != since_day %} ({{ since_day | day }}){% endif %}{% endif %}

{% endblock header %}{% block summary %}{% if headline %}**{{ headline }}**{% if summary %} {% endif %}{% endif %}{{ summary }}{% if headline or summary %}

{% endif %}{% endblock summary %}{% block milestones %}## Milestones

{% if milestones %}| Milestone | Done | Due | Likely done |{% if since %} Likely then |{% endif %}
| --- | --- | --- | --- |{% if since %} --- |{% endif %}
{% for m in milestones %}| {{ m.title }}{% if m.within %}, in {{ m.within }}{% endif %}{% if m.owner %} ({{ m.owner }}){% endif %}{% if m.hidden %} (**{{ m.hidden.count }} more inside{% if m.hidden.overdue %}, {{ m.hidden.overdue }} overdue{% endif %}{% if m.hidden.late %}, {{ m.hidden.late }} likely late{% endif %}{% if m.hidden.undated %}, {{ m.hidden.undated }} with no likely date{% endif %}**){% endif %} | {% if m.work > 0 %}{{ m.done }} of {{ m.work }}{% endif %} | {% if m.due %}{{ m.due | day }}{% if m.was_due and m.was_due != m.due %} (was {{ m.was_due | day }}){% endif %}{% endif %} | {% if m.finished %}finished {{ m.finished | day }}{% else %}{% if m.likely %}{{ m.likely | day }}{% if m.on_untaken %}\*{% endif %}{% else %}no date yet{% endif %}{% if m.days_late and m.likely %}, **{{ m.days_late }} day{{ m.days_late | pluralize }} after it's due**{% elif m.days_overdue %}, **{{ m.days_overdue }} day{{ m.days_overdue | pluralize }} overdue**{% endif %}{% endif %} |{% if since %} {% if not m.was_there %}new{% elif m.was_likely %}{{ m.was_likely | day }}{% else %}no date{% endif %} |{% endif %}
{% endfor %}{% if on_untaken %}
\* depends on work that nobody has yet
{% endif %}
{% for m in milestones %}{% if m.why %}{{ m.title }}:

{% for why in m.why %}- {{ why }}
{% endfor %}
{% endif %}{% endfor %}{% else %}No milestone is open.

{% endif %}{% endblock milestones %}{% block decisions %}{% if decisions %}## Decisions to make

{% for d in decisions %}- {{ d.title }}{% if d.milestone %} ({{ d.milestone }}){% endif %}{% if d.holds_up > 1 %}, {{ d.holds_up }} items wait for it{% endif %}{% if d.due %}, due {{ d.due | day }}{% if d.days_overdue %}, **{{ d.days_overdue }} day{{ d.days_overdue | pluralize }} ago**{% endif %}{% endif %}{% if d.owner %}, {{ d.owner }}{% endif %}
{% endfor %}
{% endif %}{% endblock decisions %}{% block waits %}{% if waits %}## Waiting and on hold

{% for w in waits %}- {% if w.kind == "hold" %}On hold{% if w.what is not starting_with(pat="until ") %}:{% endif %} {% endif %}{% if w.url %}[{{ w.what }}](<{{ w.url | replace(from="<", to="%3C") | replace(from=">", to="%3E") | safe }}>){% else %}{{ w.what }}{% endif %} ({{ w.title }}{% if w.milestone %}, in {{ w.milestone }}{% endif %}){% if w.since and not (w.kind != "hold" and w.until and w.since > w.until) %}, since {{ w.since | day }}{% endif %}{% if w.until %}, {% if w.kind == "hold" %}until{% else %}expected{% endif %} {{ w.until | day }}{% if w.late %}, **late**{% endif %}{% endif %}{% if w.ask %}, ask {{ w.ask | join(sep=", ") }}{% endif %}
{% endfor %}
{% endif %}{% endblock waits %}{% block progress %}{% if in_progress %}## In progress

{% for i in in_progress %}- {{ i.title }}{% if i.milestone %} ({{ i.milestone }}){% elif i.backlog %} (not in a planned milestone){% endif %}{% if i.status == "handed-off" %}, handed off{% endif %}{% if i.assignees %}, {{ i.assignees | join(sep=", ") }}{% endif %}
{% endfor %}
{% endif %}{% endblock progress %}{% block finished %}{% if since or until %}## Finished {% if since %}since {{ since | day }}{% else %}by {{ until | day }}{% endif %}

{% for g in finished %}### {% if g.title %}{{ g.title }}{% if g.within %}, in {{ g.within }}{% endif %}{% else %}In no milestone{% endif %}{% if g.done %}, finished{% if g.finished %} {{ g.finished | day }}{% endif %}{% if g.days_late %}, {{ g.days_late }} day{{ g.days_late | pluralize }} after it was due{% endif %}{% endif %}

{% for f in g.items %}- {{ f.title }}
{% endfor %}
{% else %}Nothing yet.

{% endfor %}{% endif %}{% endblock finished %}{% block backlog %}{% if backlogs %}{% for b in backlogs %}{{ b.title }}: {{ b.items }} item{{ b.items | pluralize }}, not planned yet

{% endfor %}{% endif %}{% endblock backlog %}{% block footer %}{% endblock footer %}
