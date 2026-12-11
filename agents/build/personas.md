# Personas

These are the five people Virtues is designed for. Every surface is reviewed
against them: chat first, and pages, the sidebar, settings and setup the same
way. The tiers decide which persona sets the defaults when two of them want
different things.

## The five

| Tier | Persona | What they want, in their words |
|---|---|---|
| Primary | Narrative seeker | "I want answers about my life written with care, in words." |
| Primary | Quantified self | "I want charts and numbers from my own data, right in the reply." |
| Secondary | Tech prosumer | "I want to find something new and beautifully polished before anyone else, with features worth showing off and posting about." |
| Tertiary | Recovery | "I want a chat that remembers my progress and setbacks, and helps me understand what drives them. Streaks and games don't help me." |
| Tertiary | Data sovereign | "I want my data on my own server, and to find out exactly what leaves it when I look." |

## How to use them

- **The two primaries set the defaults.** What a surface shows first, what
  a reply looks like, and what an empty state offers are decided by the
  narrative seeker and the quantified self. Prose and charts from the
  person's own data are both first-class answers, and a surface that only
  serves one of them is unfinished.
- **The secondary and tertiary personas are served without diluting the
  primaries.** Polish and features worth showing are for the tech prosumer.
  Memory of progress and setbacks, without guilt mechanics, is for
  recovery. For the data sovereign, where data goes
  is written down in the manual and in privacy-boundary.md; no surface
  marks work as on or off the server, because the marks worried people and
  nobody used them. Each of these goes where it does not crowd out the
  primary defaults, usually one level down.
- **A design review names all five.** For the surface under review, say what
  each persona wants from it, then rank fixes with the primaries first.
  [`tasks-plan.md`](../plan/tasks-plan.md) has a "What each persona gets"
  table that shows the shape.
- **Recovery is weighed like the other lower tiers.** It does not veto a
  feature by itself, and counts and social features are fine. What stays
  out of every page is pressure that lands as guilt: a streak you can
  break, a nag about a lapse, an overdue alarm.
- **Claims about where data goes come from code.** Whatever the manual says
  leaves the box must be read off the request path. The claims we may and
  may not make are in [privacy-boundary.md](privacy-boundary.md).

Don't add a sixth persona, rename these, or reorder the tiers. Those are the
owner's decisions; if a design seems to need a new persona, raise it.
