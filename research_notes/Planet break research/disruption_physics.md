# Planetary and asteroid catastrophic disruption physics, for a cheap but physically true game model

Scope: what a meteor strike that unbinds a small gravity-dominated planet leaves behind (largest remnant, fragment spectrum, velocities, settled system), and the cheapest sampling that stays faithful to the peer-reviewed scaling laws. Context: a ~4 km planet with scaled-up G (so strength is negligible and the body is in the pure gravity regime), up to 1024 bodies, live n-body.

Notation used throughout (Leinhardt & Stewart 2012, "LS12"):
- M_tot = M_p + M_targ; mu = M_p M_targ / M_tot (reduced mass); gamma = M_p / M_targ; V_i impact speed.
- Q_R = 0.5 mu V_i^2 / M_tot (specific energy in the centre-of-mass frame; NOT 0.5 M_p V^2 / M_targ).
- Q_RD* = the Q_R at which exactly half of M_tot stays in the largest remnant.

---

## (a) Largest remnant mass vs impact energy

### Takeaway
Use LS12's universal law M_lr/M_tot = 1 - 0.5 Q_R/Q_RD* for Q_R/Q_RD* < 1.8 and the power law M_lr/M_tot ≈ 0.24 (Q_R/Q_RD*)^-1.5 above it; for a strengthless (gravity-only) body Q_RD* for equal-mass impacts is about 1.9x the specific binding energy, so "impact energy = binding energy" only removes about a quarter of the mass, and the largest piece keeps ~74%.

### Cited Findings
- Specific impact energy is defined in the centre-of-mass frame: Q_R = 0.5 mu V_i^2 / M_tot, mu the reduced mass; Q_RD* = 0.5 mu V*^2 / M_tot at the critical speed V*. — [LS12, ar5iv 1106.6084](https://ar5iv.arxiv.org/html/1106.6084)
- Universal law (disruption regime): M_lr/M_tot = -0.5 (Q_R/Q_RD* - 1) + 0.5, i.e. 1 - 0.5 Q_R/Q_RD*. Scatter about 10% for near-head-on impacts (b = 0 and 0.35), larger for very oblique. — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- Super-catastrophic regime starts where M_lr/M_tot < 0.1, i.e. Q_R/Q_RD* >= 1.8: M_lr/M_tot = (0.1 / 1.8^eta) (Q_R/Q_RD*)^eta with eta ≈ -1.5 (lab slopes -1.2 to -1.5). Numeric: 0.1/1.8^-1.5 = 0.2415, so M_lr/M_tot = 0.2415 (Q_R/Q_RD*)^-1.5 (continuous with the linear law at 1.8). — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- Material-specific super-catastrophic fits: ice M_lr/M_tot = 0.125 (Q_R/Q'_RD*)^-1.45; basalt 0.457 (Q_R/Q'_RD*)^-1.24. — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- The linear law covers less than a factor of two in specific energy (from ~0 to 1.8 Q_RD*). — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- Equal-mass ("principal disruption curve") threshold: Q_RD*,gamma=1 = c* (4/5) pi rho_1 G R_C1^2, R_C1 = radius of a sphere of mass M_tot at rho_1 = 1000 kg/m^3; V*_gamma=1 = (32 pi c*/5)^0.5 (rho_1 G)^0.5 R_C1. c* is the ratio of Q_RD* to the specific gravitational binding energy U/M = 3 G M_tot / (5 R_C1). — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- c* values: strengthless hydrodynamic planet-sized bodies c* = 1.9 ± 0.3 (mu_bar = 0.36 ± 0.01); small bodies of various strengths c* = 5 ± 2 (mu_bar = 0.37); LS12's own rubble-pile runs c* = 4.3 (mu_bar = 0.35); strong rock c* = 6.4. — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- Mass-ratio correction: Q_RD*(gamma) = Q_RD*,gamma=1 · [ (gamma+1)^2 / (4 gamma) ]^(2/(3 mu_bar) - 1). Equal masses disrupt at the lowest impact speed; a small impactor needs more Q_R. With mu_bar = 0.36 the exponent is 0.852. — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- Impact-angle correction: b = sin(theta); grazing starts at b_crit = R/(R+r). Interacting projectile fraction alpha = (3 r l^2 - l^3)/(4 r^3), l = projected overlap length; mu_alpha = alpha M_p M_targ / (alpha M_p + M_targ); Q'_RD* = Q_RD* (mu/mu_alpha)^(2 - 3 mu_bar/2). Fitted only for alpha > 0.5. Grazing impacts (b > b_crit) jump from merging to hit-and-run. — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- General gravity-regime law (strength dropped): Q_RD* = q_g (rho_1 G)^(3 mu_bar/2) R_C1^(3 mu_bar) V*^(2 - 3 mu_bar), q_g = (1/8)(32 pi c*/5)^(3 mu_bar/2); global fit q_g = 1.0, mu_bar = 0.35. Slower impacts at the same energy are more disruptive (V* term). — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- Benz & Asphaug 1999 (SPH, monolithic): Q_D* = Q0 (R/1 cm)^a + B rho (R/1 cm)^b (cgs). Basalt 5 km/s: Q0 = 9.0e7 erg/g, a = -0.36, B = 0.5, b = 1.36; basalt 3 km/s: 3.5e7, -0.38, 0.3, 1.36; ice 3 km/s: 1.6e7, -0.39, 1.2, 1.26; ice 0.5 km/s: 7.0e7, -0.45, 2.1, 1.19. Strength-to-gravity transition at R ~ 100-200 m (weakest bodies ~300 m diameter). — [Benz & Asphaug 1999, ar5iv astro-ph/9907117](https://ar5iv.labs.arxiv.org/html/astro-ph/9907117)
- B&A 1999 linear law: M_lr/M_pb = -s (Q/Q_D* - 1) + 0.5 with s = 0.35 (basalt 5 km/s), 0.5 (basalt 3 km/s), 0.6 (ice 3 km/s). Bodies above ~1 km are almost fully shattered yet stay bound: their largest remnants are reaccumulated rubble piles, and Q_D* rises with size because dispersal, not shattering, is the bottleneck. — [B&A 1999](https://ar5iv.labs.arxiv.org/html/astro-ph/9907117)
- Alternative smooth fit (SPH/N-body, 10 km targets, 125 runs, includes reaccumulation): M_lr/M_tot = 1 / {1 + [0.6 + 56 exp(-1.0 v)] (Q_eff/Q_D*)^(0.8 + 8 exp(-0.7 v))}, v in km/s; Q_eff = Q · A/(pi r^2), A = overlap area of target and projectile disks. — [Ševeček et al. 2017, ar5iv 1803.10666](https://ar5iv.arxiv.org/html/1803.10666)

### Inferences
- For TechnoApe's scaled-up G the strength term (Q0 R^a) is negligible against the gravity term, so the strengthless planet value c* ≈ 1.9 is the right one; c* ≈ 4-5 applies to rubble-pile planetesimals with dissipative collisions.
- Mapping the game's current threshold "E > 3GM^2/(5R)" onto LS12: Q_RD*,gamma=1 = c* · U/M_tot, so Q_R = U/M corresponds to Q_R/Q_RD* = 1/c* ≈ 0.53 → M_lr/M_tot ≈ 0.74 (equal-mass case). A half-mass loss needs ~1.9 x binding energy; the super-catastrophic regime starts at ~3.4 x binding energy (1.8 x 1.9). So "breaks into pieces" at E = E_bind is physically "loses a quarter of its mass, keeps one big body" — consistent with the design rule that the biggest piece stays Terra.
- LS12 uses rho_1 = 1000 kg/m^3 as a fixed normalisation, not the body's density; a physically true port can use c* times the body's actual binding energy (3 G M_tot / 5 R with the real R) — the ratio form is what matters. This is an inference from LS12's statement that c* measures the offset from U.
- Meteor vs planet means gamma << 1: the mass-ratio factor [(gamma+1)^2/(4 gamma)]^0.852 is large (gamma = 0.01 → ~25.5^0.852 ≈ 15.8), i.e. a small meteor must carry ~16x more Q_R than an equal-mass collider. Energy of the meteor alone is therefore not the right input; use Q_R with mu and this correction.

### Gaps
- LS12 §4.2 hit-and-run numeric boundaries and §5 transition maps were not extracted.
- No source here gives Q_RD* for G scaled away from the real value explicitly; the inference relies on the gravity-regime laws scaling with G as written.

---

## (b) Size/mass distribution of other fragments and how count scales with energy

### Takeaway
LS12: the tail below the largest remnant is a single cumulative power law N(>r) = C r^-beta with beta = 2.85 (N(>m) ∝ m^-0.95, differential dN/dm ∝ m^-1.95), and the second-largest remnant M_slr = (3 - beta) M_rem / (N_slr beta) ≈ 0.026 M_rem; the count is set by the smallest body you resolve, not by the energy, and with beta = 2.85 most tail mass sits in small bodies.

### Cited Findings
- Tail of post-collision bodies smaller than the largest remnant is a smooth single power law; cumulative slope beta < 3 required by the analytic model; LS12 uses beta = 2.85, "tightly constrained by simulations". — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- Second-largest remnant: M_slr/M_tot = (3 - beta)(1 - N_lr M_lr/M_tot) / (N_slr beta); standard N_lr = 1, N_slr = 2; equal-mass hit-and-run N_lr = 2, N_slr = 4. — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- Ševeček 2017 fits for 10 km targets: cumulative N(>D) ∝ D^q with q = -12.3 + 0.75 v + [(11.5 - 1·v) exp(-5e-3 Q_eff/Q_D*)] / [1 + 0.1 (Q_eff/Q_D*)^-0.4] (low speeds; uncertain at 7 km/s); largest fragment (not remnant) M_lf/M_tot = 1 / {0.24 v^3 (Q/Q*)^(-0.6 - 2 exp(-0.3 v)) + exp(-0.3 v)(Q/Q*) + 11 + 2 v}. These SFDs are steep and differ significantly from scaled-down 100 km results except near Q/Q_D* ≈ 1. — [Ševeček et al. 2017](https://ar5iv.arxiv.org/html/1803.10666)
- Durda et al. 2007 (161 SPH/N-body runs, 100 km basalt targets) find a large variety of SFD shapes (slopes and breaks) depending on impact conditions; monolithic targets give a lack of intermediate-sized bodies and a very steep slope for small ones, pre-shattered targets (Koronis case) give ~4 similar-sized largest fragments. — [Durda et al. 2007 record](https://experts.arizona.edu/en/publications/size-frequency-distributions-of-fragments-from-sphn-body-simulati/); [Michel et al. 2015 review, ar5iv 1502.03929](https://ar5iv.arxiv.org/html/1502.03929)
- Real family examples: Eunomia M_lr/M_pb ≈ 0.67 (barely disruptive), Koronis M_lr/M_pb ≈ 0.04 (highly catastrophic). — [Michel et al. 2015](https://ar5iv.arxiv.org/html/1502.03929)

### Inferences (derived from LS12's power law; arithmetic shown)
- In mass: N(>m) = N_slr (m/M_slr)^(-beta/3) = 2 (m/M_slr)^-0.95. The ask's "eta ≈ 1.85" is the differential mass index (1 + beta/3); LS12's value gives 1.95.
- Count to a resolution cut m_min: N ≈ 2 (M_slr/m_min)^0.95. 1024 bodies ↔ M_slr/m_min ≈ 710 (radius ratio ≈ 8.9).
- Mass in the tail above radius r: M_rem [1 - (r/r_slr)^(3-beta)] = M_rem [1 - (r/r_slr)^0.15]. With a 1024-body cap only ~28% of M_rem is in resolved bodies; ~72% is below the cut. Half of the tail mass needs ~10^6 bodies. So the count must be capped by resolution, and the unresolved mass needs an explicit home (dust/ring particles drawn on GPU only, or reaccreted onto the nearest big body). This is the single biggest modelling choice.
- Count vs energy: M_rem = M_tot - M_lr grows with Q_R, so at fixed m_min count ∝ M_rem^0.95 (M_slr ∝ M_rem). In the linear regime M_rem/M_tot = 0.5 Q_R/Q_RD*, so N ∝ (Q_R/Q_RD*)^0.95 — roughly linear in energy, saturating as M_rem → M_tot in the super-catastrophic regime. LS12's tail is a mass budget; the energy decides the mass, the cut decides the count.
- Super-catastrophic limit: LS12's M_slr formula gives M_slr ≈ 0.026 M_rem, which can exceed M_lr when M_lr/M_tot < ~0.025 (Q_R/Q_RD* > ~7); clamp M_slr <= M_lr.

### Gaps
- No unified, peer-reviewed SFD law valid from cratering to super-catastrophic for planet-sized strengthless bodies; LS12's beta = 2.85 is one fit, Ševeček's q formula is for 10 km rocky asteroids with strength.

---

## (c) Fragment velocities

### Takeaway
Fragment speeds scale with the escape speed of the colliding mass: most mass leaves near v_esc, smaller fragments faster, with an exponential tail; the largest remnant moves with the centre of mass for head-on hits.

### Cited Findings
- LS12 velocities in units of V_esc = (2 G M_tot / R_C1)^0.5. Mass fraction in the lowest-velocity bin A = -0.3 M_lr/M_tot + 0.3; binned mass falls exponentially with velocity, slope S = 10^A / [ln(10) Δv (M_rem/M_tot)], M_rem = M_tot - M_lr. — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- Largest remnant velocity: centre-of-mass velocity for b = 0; keeps V_targ for b > 0.7; roughly linear in between. Hit-and-run at b = 0.9: target loses ~10% of its pre-impact speed. — [LS12](https://ar5iv.arxiv.org/html/1106.6084)
- B&A 1999: remnant velocity decreases with remnant mass; normalised to the parent's escape speed it is roughly independent of target size and angle; ~100 m/s for basalt when the impactor is >= half the parent's size. — [B&A 1999](https://ar5iv.labs.arxiv.org/html/astro-ph/9907117)
- Ševeček 2017 (10 km parent, v_esc ≈ 6.1 m/s): main peak near v_esc for cratering; a second (antipodal ejection) peak near Q/Q_D* ≈ 0.3; tail beyond 100 m/s (~16 v_esc) for Q/Q_D* >~ 10. — [Ševeček et al. 2017](https://ar5iv.arxiv.org/html/1803.10666)
- Smaller fragments generally faster but with wide scatter per mass, so no power-law fit; reaccumulation happens when relative speeds are ~m/s, below mutual escape speed. — [Michel et al. 2015](https://ar5iv.arxiv.org/html/1502.03929)
- LS12: gravitational reaccumulation has negligible effect on the largest remnant in the super-catastrophic regime. — [LS12](https://ar5iv.arxiv.org/html/1106.6084)

### Inferences
- A cheap faithful draw: speed v = v_esc · (1 + X), X ~ Exponential(scale k), k rising with Q_R/Q_RD* (fit k so the escaping mass equals M_rem minus what should reaccrete); direction a cone around the impact axis plus antipodal component for Q_R/Q_RD* ≈ 0.3; enforce total momentum = M_tot V_cm. Scale by m^-small exponent so small bodies are faster on average.
- Bodies drawn below mutual escape speed will reaccrete under the live n-body, so the game need not script reaccumulation: draw the post-fragmentation state (~seconds-to-minutes after impact) and let gravity do the rest.

### Gaps
- LS12's Eq. 39 (fragment velocities relative to the largest remnant) was not extracted; the full velocity form should be checked in the PDF ([arXiv 1106.6084](https://arxiv.org/pdf/1106.6084)).

---

## (d) What the system looks like after settling

### Takeaway
Gravity-regime remnants are reaccumulated rubble piles; reaccumulation takes ~1/sqrt(G rho) (hours for real G, shorter with scaled-up G); outcomes include satellites around the remnant (SMATS), bound pairs among escaping fragments (EEBs), oblate/top-shaped and elongated aggregates, and for giant oblique impacts a disk outside the Roche limit that tends to build one moon.

### Cited Findings
- Bodies > ~1 km in the gravity regime are almost entirely shattered but largely reaccrete into rubble piles because fragment relative speeds are below the aggregate's escape speed. — [B&A 1999](https://ar5iv.labs.arxiv.org/html/astro-ph/9907117)
- Michel et al. 2001 (Science 294:1696) first showed large family members form by gravitational reaccumulation of smaller fragments; the same process makes satellites around the largest remnant. — [Michel et al. 2003 Icarus citing it](https://www.astro.umd.edu/~dcr/reprints/michel_icarus160,10.pdf); [Michel & Richardson abstract](https://irtfweb.ifa.hawaii.edu/~sjb/CD07/abstracts/Michel.CTabs.pdf)
- Timescales: fragmentation lasts seconds to tens of seconds for a 100 km body; reaccumulation scales as 1/sqrt(G rho) and is at least hours for rho = 1-3 g/cm^3; N-body runs last hours to days. Simulations use a normal coefficient of restitution ~0.5 (lab granite ~0.8). — [Michel et al. 2015](https://ar5iv.arxiv.org/html/1502.03929)
- Reaccumulated bodies commonly form oblate spheroids, some with a spinning-top equatorial ridge, directly from one disruption (Ryugu/Bennu). — [Michel et al. 2020, Nat. Commun. 11:2655 (PubMed)](https://pubmed.ncbi.nlm.nih.gov/32461569/)
- Durda et al. 2004 (161 runs, 100 km targets): debris orbiting the reaccreted target form SMAshed Target Satellites (SMATS); fragments bound to each other form Escaping Ejecta Binaries (EEBs); most effective case: 34 km projectile at 3 km/s, ~30°. — [Durda et al. 2004 record](https://experts.arizona.edu/en/publications/the-formation-of-asteroid-satellites-in-large-impacts-results-fro/)
- Haumea: graze-and-merge of two comparable bodies leaves a fast-spinning triaxial body (Jacobi-like, axes ~1920 x 1540 x 990 km at 2.6 g/cm^3) that sheds mass at low speed from its tips, forming a family; later density 1885 kg/m^3 (Ortiz 2017) conflicts with a uniform Jacobi ellipsoid, and the model needs an unusually slow impact. — [Leinhardt et al. 2010, ar5iv 1003.5822](https://ar5iv.arxiv.org/html/1003.5822); [Haumea shape paper, ar5iv 1402.4456](https://ar5iv.arxiv.org/html/1402.4456)
- Moon-forming impact (Canup 2004, ~100 SPH runs): favoured impacts ~45°, v_inf < 4 km/s; orbiting material 10-30% vapour, lying outside the Roche limit; most likely outcome a single moon just outside the Roche limit (a_R ≈ 3 R for lunar-density material); ~65% of impacts put more than a lunar mass beyond the Roche limit. — [Canup 2004 (SwRI pdf)](https://www.boulder.swri.edu/~robin/canup2004a.pdf); [later summary, arXiv 1701.02705](https://arxiv.org/pdf/1701.02705)

### Inferences
- With scaled-up G the reaccumulation time t ~ 1/sqrt(G rho) shrinks as G^-0.5 (G x 100 → 10x faster), which helps play: the settled state can arrive in minutes.
- Live n-body with sticky/merge-on-slow-contact collisions (restitution ~0.5, merge if relative speed < mutual escape speed) will produce reaccretion, contact pairs and satellites on its own; scripted shapes are not needed. Merged pieces should take a shape: oblate for slow, spinning reaccretion; elongated/bilobed for two pieces that touch at low speed (inference: matches contact binaries like Arrokoth/67P, not sourced here).
- Material inside the Roche limit of the remnant (~2.5-3 R for equal densities) should be kept as a ring/disk (GPU particles), outside it allowed to accrete into moonlets — consistent with Canup's outcome.

### Gaps
- Durda 2004 quantitative satellite frequencies, size ratios and orbits: PDF not readable via fetch.
- Holsapple's rubble-pile equilibrium-shape and spin limits, and the contact-binary formation papers (Arrokoth, 67P), were not fetched; no citations for them here.
- Michel 2020 shape statistics (fractions oblate vs elongated) not available (paywall/captcha).

---

## (e) Cheapest faithful sampling algorithm; what games do

### Takeaway
No game publishes its fragment law; Universe Sandbox sizes fragments from the ejected volume and a global cap. The faithful cheap model is LS12: compute Q_R and Q_RD*, get M_lr, draw the tail from the truncated beta = 2.85 power law down to a resolution cut, put the unresolved mass into dust/ring or reaccretion, and draw speeds in units of v_esc.

### Cited Findings
- Universe Sandbox: fragment count used to depend on simulation speed; now fragment size is based on the total volume of material to eject at the start of the collision and the total number of fragments allowed in the simulation (a global cap); later updates changed "how we determine the number of fragments" so fragments last longer and results match across speeds; core physics (gravity, collisions, spin and Roche fragmentation) moved to Unity DOTS. — [Steam discussion (developer)](https://steamcommunity.com/app/230290/discussions/0/5069383987781932778); [Update 29.1](https://universesandbox.com/blog/?p=4994); [Update 32.3](https://universesandbox.com/blog/?p=5617)
- A 2022 user complaint: fragments from large collisions became similar-sized and large. — [Steam discussion](https://steamcommunity.com/app/230290/discussions/0/5069383987781932778)
- Monte-Carlo collisional evolution codes (main-belt models) use exactly such parametric relations (M_lr, M_lf, slope q vs Q/Q_D*) instead of simulations. — [Ševeček et al. 2017](https://ar5iv.arxiv.org/html/1803.10666)

### Inferences (recommended algorithm, O(N) in fragments, deterministic from seed)
1. M_tot, mu, gamma, b from the strike. Q_R = 0.5 mu V^2 / M_tot.
2. U = 3 G M_tot / (5 R_tot) (R_tot of the merged volume). Q_RD*,gamma=1 = c* U/M_tot with c* = 1.9 (strengthless). Apply mass-ratio factor [(gamma+1)^2/(4 gamma)]^(2/(3·0.36) - 1) and, if wanted, the angle factor (mu/mu_alpha)^(2 - 1.5 mu_bar).
3. x = Q_R/Q_RD*. If x < 1.8: f = 1 - 0.5x; else f = 0.2415 x^-1.5. M_lr = f M_tot (if M_lr >= M_targ the strike merges/craters: no break).
4. M_rem = M_tot - M_lr; M_slr = min(M_lr, (3 - 2.85) M_rem / (2 · 2.85)).
5. m_min from the body cap: m_min = M_slr (2/N_cap)^(1/0.95), or from the smallest block chunk the engine can represent, whichever is larger.
6. Draw masses by inverse CDF of N(>m) ∝ m^-0.95 on [m_min, M_slr] (u uniform in [0,1): m = (m_min^-0.95 - u(m_min^-0.95 - M_slr^-0.95))^(-1/0.95)), first two fixed at M_slr, until the resolved budget M_rem[1 - (r_min/r_slr)^0.15] is spent; the rest (~70% of M_rem at 1024 bodies) goes to unresolved dust: bound part → ring/disk particles or returned to M_lr, unbound part → removed.
7. Speeds: v = V_esc(M_tot, R_tot)·(1 + Exp(k)), k from LS12's A = 0.3(1 - f) lowest-bin fraction; directions in the impact half-space plus antipodal spall; correct so total momentum = M_tot V_cm; largest remnant gets V_cm (b ~ 0) blended to V_targ for b > 0.7.
8. Positions: inside the parent's volume (shells from the impact point), so pieces start overlapping and the live n-body plus merge-below-escape-speed rule performs the reaccumulation, satellites and contact pairs.
- The cost is dominated by the n-body, not the sampling; the sampling is a few hundred random draws.

### Gaps
- Kerbal Space Program mods and Space Engine: no published fragment models found in this pass.
- Universe Sandbox's exact formula for fragment count/size is not public.
