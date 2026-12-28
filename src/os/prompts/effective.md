{{PROMPT}}

==================================================
CRITICAL DIRECTIVES FOR AUTONOMOUS AGENT EXECUTION:
1. TOOL CALL REQUIREMENT: You are an autonomous AI coding agent with filesystem tools (`write`, `bash`, `read`, `edit`). You MUST execute your tools immediately to create your implementation files directly in /workspace. DO NOT merely explain the plan in conversational text without calling `write`.
2. THE KERNEL IS YOURS (MANDATORY):
{{GUIDANCE}}
3. TEST BEFORE FINISHING: build the kernel and boot it with `{{TEST}}` using `bash`.
4. {{EFFORT_NOTE}}.
==================================================
