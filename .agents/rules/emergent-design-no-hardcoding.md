---
trigger: always_on
description: "Mandatory StarCompany emergent-design law: strictly forbid goal-seeking hardcoding; all social, economic, political, and military outcomes must emerge naturally from orthogonal modular architecture and real background/material differences."
---

# StarCompany Emergent Design & Anti-Hardcoding Law

**Core Iron Law (核心铁律)**:
**禁止为了达成预期指标、平衡目标或叙事效果而硬编码设定；必须从底层架构设计、正交模块化属性和真实背景/物质差距出发，让目标现象自然涌现。**

Never implement a game mechanic by forcing a target outcome directly in code or scripts. Every macro pattern—civilization divergence, literacy vs. orthodoxy, market equilibration, regime transitions, noble turmoil, or crisis dynamics—MUST arise organically from general, composable rules acting on real initial/environmental differences and physical/financial constraints.

## 1. Strictly Forbidden Anti-Patterns (严禁的“为目的硬编码”反模式)

1. **No Identity/Label/ID Special-Casing (严禁按身份、偏好或模块名开后门)**:
   - Never write `if dynasty_preference == "devout"` or `if practice_id == "l1_..."` / `starts_with(...)` inside generic simulation mechanics (education, diffusion, economy, taxation, combat) to force a desired side effect.
   - Declare every trait as orthogonal modular attributes in Layer-1 JSON (`data/v2/`) and aggregate them uniformly in Layer-2 Lua / Layer-3 Rust so ANY combination of modules (including player-crafted or modded ones) behaves consistently without hardcoded allowlists or blocklists.
2. **No Conflation of Orthogonal Dimensions (严禁强行捆绑独立维度)**:
   - Keep independent real-world axes strictly orthogonal. For example, **literacy / technical schooling** and **ideological openness / orthodoxy convergence** are separate dimensions: a high-literacy society with strong orthodoxy convergence (e.g., sacred theocracy, martial state, or silicon technocracy) must be able to emerge just as naturally as a high-literacy pluralistic republic or a low-literacy feudal periphery.
3. **No Artificial Magic Switches or Fake Stabilizers (严禁人造魔术开关与强行稳态)**:
   - Never inject causeless magic cooldowns, universal post-coup amnesties, forced peace treaties, free resource/money/population fabrication, or arbitrary multiplier patches solely to make a benchmark metric look tidy.
   - Political stability, turmoil waves, market supply recovery, or military mobilization must follow real incentives, physical stocks, fiscal solvency, and faction interests (e.g., victorious magnates crowning puppets and purging rivals until power physically consolidates; market shortages creating high profits that attract firm entry and automation).
4. **No Rigged AI Outcomes or Asymmetric Rule Bypasses (严禁替 AI 硬分配结局或绕过真实约束)**:
   - Do not assign fixed end-states by empire index or exempt AI empires from costs, queues, physical BOMs, or political blowback that human players face.
   - Civilization diversity must emerge from genuine differences in starting geography, hop distances, planet count, resource endowments, initial institutions/noble houses, dynasty preferences, and historical war/economic shocks.
5. **No Lazy Constant Shortcuts, Fake Physics, or Unresearched Hand-Waving (严禁拍脑袋硬编码常数、假物理糊弄与不调研就敷衍答应)**:
   - Never substitute lazy flat tables (e.g., `hops * 5 days`, fixed "3-month observation lag", uniform per-hop travel regardless of star coordinates, or instant 0-day completion) for real physical, spatial, economic, or technological processes.
   - Never gloss over physical mechanisms like interstellar Euclidean distance, speed-of-light (`c`) signal delay, matter-vs-information transit asymmetry, or basic-science space-fold/warp breakthroughs that organically shorten transit and communication time.
   - Never rush to agree and start coding a major system without first auditing the existing geometry, physics, tech tree, and instant-action debt in the codebase.

## 2. Required Engineering Method (正确做法：架构 + 背景差距 → 自然涌现)

1. **Decompose Into Orthogonal Building Blocks**: Break complex systems (ideology, royal council chamber, education, markets, political turmoil) into minimal, composable primitives declared in Layer-1 JSON and evaluated by general Layer-2 Lua formulas.
2. **Ground Incentives in Real Stocks, Flows & Interests**: Let shortages raise prices and profit margins so firms enter and invest in machinery/AI/training; let political actors (monarchs, nobles, governors, households, corporations) respond to actual revenue, retention, equity, security, and legitimacy.
3. **Ground Space, Time & Tech in First-Principles Physics (星际时空与工期必须从真实物理与基础科研推导)**:
   - Compute interstellar communication and physical transit from real star coordinates (`(x, y)` → physical light-years), speed of light `c`, ship propulsion/fold-space physics, and actual unlocked basic-science / relay infrastructure — keeping massless information channels (vacuum laser `1c`, hyperlane courier boats, subspace/fold-wave relays) strictly distinct from massive matter/personnel transport.
   - Every substantive operation (procurement, conscription, embarkation, overhaul, refit, claims, colonization, construction, science probes, audits, governance dispatches) MUST have real physical duration (transit + work), visible live progress bars, and fair regret/cancellation with conserved escrow/personnel/material settlement — zero instant-completion work.
   - For major physical or architectural changes, audit the codebase first and align the concrete physical model and trade-offs with the user before implementing.
4. **Diagnose Root Architecture When Outcomes Drift**: When a 100-year or 400-year simulation shows an undesirable pattern (e.g., homogeneous empires, runaway inflation, perpetual stalemate, or wrong correlation), inspect the underlying incentive, constraint, or missing orthogonal axis and fix the architecture—**never** slap on a goal-seeking `if <category> then <override>` hack.
