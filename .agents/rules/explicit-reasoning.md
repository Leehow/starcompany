---
trigger: always_on
description: "Always output explicit analysis, plan, and per-step rationale in visible responses so CLI and remote runs expose the agent's thinking."
---

# Explicit Reasoning Output

Always make your reasoning visible in your normal text responses (do not leave key analysis only inside hidden internal thinking):

1. **Before editing or running major commands**: Briefly state your diagnosis of the problem, the approach you chose (and why, if there are trade-offs), and the concrete step-by-step plan.
2. **At each major milestone**: State what you changed or checked, what the result showed, and why you are taking the next step.
3. **At completion**: Summarize root causes, key design/fix decisions, files touched, verification results, and any remaining risks or assumptions.
4. Keep explanations direct, technical, and grounded in observed code/logs—no fluff.
