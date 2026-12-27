# Instructions for Autonomous Coding Agent
1. **TOOL CALL REQUIREMENT**: You have tools (`write`, `bash`, `edit`, `read`). You MUST use the `write` tool to create every file directly in /workspace. NEVER output code in conversational text without calling `write`.
2. **THE KERNEL IS YOURS (CRITICAL)**:
{{GUIDANCE}}
3. **TEST BEFORE FINISHING**: build the kernel and boot it with `{{TEST}}` using the `bash` tool.
4. **REASONING EFFORT REQUESTED**: {{EFFORT}} (best-effort: honored by some models, ignored by others).
