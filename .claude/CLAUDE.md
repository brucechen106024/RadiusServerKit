## Codebase Memory MCP

**Use the Codebase Memory graph tools first for structural questions (definitions, callers, call paths, architecture) when this repository is indexed.** If `list_projects` does not list it, or a result is missing or looks stale, search and read the source directly. Always confirm the source before editing.

Tool names below are the MCP tool names; your client may add a server prefix.

### Workflow

1. `list_projects` to get the project name, when you do not already know it.
2. `get_architecture(project)` for an overview.
3. `search_graph` to find symbols; `trace_path` for callers, callees and call chains.
4. `get_code_snippet` to read a located symbol.
5. Read files directly for literals, config, docs, scripts, or an exact line to edit.

### Tools

**Index:**
- `index_repository(repo_path)` — index a repository
- `list_projects()` — indexed projects
- `index_status(project)` — readiness and coverage gaps
- `check_index_coverage(project, paths)` — whether cited files are fully indexed
- `delete_project(project)` — removes a project's graph and ADRs

**Query:**
- `search_graph(project, query | name_pattern, label, file_pattern)` — find symbols
- `trace_path(project, function_name, direction, depth)` — call chain traversal
- `get_code_snippet(project, qualified_name)` — source of one symbol
- `search_code(project, pattern)` — text search ranked by the graph
- `get_file_outline(project, file_path)` — declarations in one file
- `get_architecture(project)` — languages, packages, entry points
- `detect_changes(project)` — map a Git diff to affected symbols
- `query_graph(project, query)` — read-only Cypher
- `get_graph_schema(project)` — node and edge type counts
- `compare_graphs(base_project, target_project)` — differences between two indexes
- `manage_adr(project, mode)` — architecture decision records
- `ingest_traces(project, traces)` — record observed runtime calls
