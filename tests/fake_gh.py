#!/usr/bin/env python3
"""A fake `gh` for offline tests. State lives in $FAKE_GH_STATE (JSON); every call is appended to $FAKE_GH_LOG.

State shape:
  {"home": "owner/repo",
   "default_author": "owner",             # author of issues that do not name one (association OWNER)
   "issues": {"owner/repo#N": {"id": int, "title": str, "state": "open"|"closed", "labels": [str], "body": str,
                               "state_reason": str|null,
                               "author": str|null, "author_type": "User"|"Bot", "association": str,
                               "editors": [str|null|{"login": str, "type": "Bot"}, ...],
                               "is_pr": bool,                  # listed by the REST issues endpoint as a pull request
                               "graphql_body": str}},          # body returned by GraphQL when it differs from REST
   "blocked_by": {"owner/repo#N": ["owner/repo#M", ...]},
   "prs": [{"number": int, "isDraft": bool, "url": str, "author": {"login": str}, "isCrossRepository": bool,
            "closingIssuesReferences": [{"number": int, "repository": {"name": str, "owner": {"login": str}}}]}],
   "prs_by_repo": {"owner/repo": [...]},                # overrides the home-only "prs" fallback
   "pr_list_failures": {"owner/repo": "message"},
   "collaborators": {"owner/repo": ["login", ...] | {"login": "write"|"triage"|...}},
   "collaborators_forbidden": bool,                   # 403 instead of 404
   "codeowners": {"owner/repo": {".github/CODEOWNERS": "text"}},
   "contents_fail": bool,                             # 500 from the contents endpoint
   "fail_graphql": bool,
   "metadata_batch_fault": "omit" | "nested" | "wrong-alias",
   "history_batch_fault": "omit" | "wrong-identity",
   "fail_graphql_for": ["owner/repo#N", ...],         # GraphQL fails for these issues only
   "graphql_no_cursor": bool,                         # hasNextPage true without endCursor
   "graphql_repeat_cursor": bool,                     # every page returns the same endCursor, with hasNextPage true
   "edits_page_size": int,                            # narrower cap on the page size requested in the query
   "patch_fail": bool,                                # every PATCH of an issue body fails (HTTP 502)
   "patch_fail_after": int,                           # that many PATCHes succeed, then every later one fails
   "patch_lost": bool,                                # a PATCH applies, then gh fails as if the answer was lost
   "writer": {"login": str, "type": str},             # the authenticated account (`gh api user`); default the default author
   "writer_fail": bool,                               # `gh api user` fails (HTTP 403, as for an app token)
   "edit_on_read": {"issue": "owner/repo#N", "read": int, "body": str, "editors": [...]},
                                                      # another person's edit, made just before that edit-history read of the issue;
                                                      # with "fail": true that read fails instead
   "edit_on_get": {"issue": "owner/repo#N", "read": int, "set": {...}},
                                                      # sets these issue fields (such as "is_pr") just before that REST read of it;
                                                      # with "remove": true the issue is gone from that read on (HTTP 404);
                                                      # with "repository_identities": {...} those repos/<owner>/<repo> answers change then
   "issues_list_fail_message": str,                   # the REST issue list fails with this text; {GH_TOKEN}, {$NAME} (any variable) and {HOME} expand
   "issues_list_drop_number": bool,                   # the REST issue list omits "number" (a malformed response)
   "issues_list_pages": [["owner/repo#N", ...], ...], # the REST issue list as these pages; --paginate writes every one
   "issues_list_silent": bool,                        # the REST issue list prints nothing and exits 0
   "graphql_page_info": {...},                        # replaces the edit history's pageInfo as given
   "accounts": [str, ...],                            # logins users/<login> finds, beside every owner the state names
   "repositories": ["owner/repo", ...],               # repositories repos/<owner>/<repo> finds, beside every one the state names
   "repository_identities": {"owner/repo": {"full_name": str, "id": int}},
   "repository_identity_after_pr_list": {"owner/repo": {"full_name": str, "id": int}},
   "private_repositories": ["owner/repo", ...],       # exist, but the token cannot see them: every lookup in them answers 404
   "fail_paths": {"users/owner": str, ...},           # these API paths fail with this text
   "pull_gate": {"owner/repo#N": {"head": sha, "moved_head": sha, "commit": sha, "state": "OPEN"|"CLOSED"|"MERGED",
                                  "author": str|null, "author_type": "User"|"Bot",     # the pull request's author
                                  "draft": bool, "cross_repository": bool, "base": str, "base_sha": sha|null,
                                  "potential_merge_sha": sha|null, "merge_commit_sha": sha|null,
                                  "integration_sha": sha|null,                         # shorthand: potentialMergeCommit when OPEN, mergeCommit when MERGED
                                  "mergeable": "MERGEABLE"|"CONFLICTING"|"UNKNOWN", "review_requests": int,
                                  "threads": [bool, ...], "threads_total": int,      # isResolved of each review thread
                                  "comments": [{"author": str|null, "type": "User"|"Bot", "body": str,
                                                "hidden": bool, "edited_at": str|null}],
                                  "comments_total": int,                             # pads with filler comments
                                  "comments_page_totals": [int, ...],                # the totalCount each comment page reports, by page
                                  "comments_repeat_cursor_from": int,                # from this page on, a comment page answers the
                                                                                     # cursor it was sent as its endCursor, with a next page
                                  "graphql_errors": bool,                            # the pull request read answers errors beside its data
                                  "contexts": null | [{"kind": "check_run", "name": str, "status": str,
                                                       "conclusion": str|null, "app": int|null,
                                                       "started": str|null, "completed": str|null}
                                                      | {"kind": "status", "name": str, "state": str,
                                                         "created": str|null}],
                                  "contexts_total": int}},
                                                      # the merge-gate GraphQL reads: the pull request, its comments
                                                      # page by page, the checks of its head by oid, and the head
                                                      # reread, which answers "moved_head"
   "pull_gate_rules": {"owner/repo": {"branch": [rule, ...]}},  # rules/branches/<branch>?per_page=100
   "classic_protection": {"refs/heads/<branch>": rule},  # classic branch protection by the query's $qualified ref
   "branches": {"owner/repo": {"branch": {...}}},     # repos/<owner>/<repo>/branches/<branch> answers this; any other branch
                                                      # answers an unprotected branch (protection.enabled false)
   "record_env": [str, ...],                          # appends these variables' values, JSON, to $FAKE_GH_LOG.env
   "issue_comments": {"ID": {"id": int, "issue": "owner/repo#N", "author": str, "author_type": "User"|"Bot",
                             "body": str}},           # REST issue comments, keyed by comment ID
   "comment_patch_fail": bool,                        # every PATCH of an issue comment fails (HTTP 502)
   "comment_patch_fail_after": int,                   # that many comment PATCHes succeed, then every later one fails
   "comment_patch_lost": bool,                        # a comment PATCH applies, then gh fails as if the answer was lost
   "comment_patch_mismatch": str,                     # after a successful comment PATCH, replace the body with this text
   "comment_get_fail": bool,                          # every GET of an issue comment fails (HTTP 502)
   "comment_get_fail_after": int}                     # that many comment GETs succeed, then every later one fails
"""
import json, os, re, sys
from urllib.parse import unquote

def load():
    with open(os.environ["FAKE_GH_STATE"]) as f:
        return json.load(f)

def save(state):
    with open(os.environ["FAKE_GH_STATE"], "w") as f:
        json.dump(state, f)

def author_of(state, it):
    return it.get("author", state.get("default_author", "owner"))

def writer_of(state):
    return state.get("writer", {"login": state.get("default_author", "owner"), "type": "User"})

def issue_obj(state, key):
    slug, num = key.split("#")
    it = state["issues"][key]
    author = author_of(state, it)
    obj = {"number": int(num), "id": it["id"], "node_id": it.get("node_id"), "title": it["title"], "state": it["state"],
           "state_reason": it.get("state_reason"), "labels": [{"name": n} for n in it.get("labels", [])],
           "body": it.get("body", ""), "milestone": None,
           "html_url": f"https://github.com/{slug}/issues/{num}",
           "repository_url": f"https://api.github.com/repos/{slug}",
           "user": {"login": author, "type": it.get("author_type", "User")} if author else None,
           "author_association": it.get("association", "OWNER")}
    if it.get("is_pr"):
        obj["pull_request"] = {"url": f"https://api.github.com/repos/{slug}/pulls/{num}"}
    return obj

def repositories(state):
    """Every repository the state names: the home, those of its issues, collaborators and CODEOWNERS
    files, and those it lists in "repositories" or "private_repositories"."""
    names = [state.get("home", "")] + [k.split("#")[0] for k in state.get("issues", {})]
    names += list(state.get("collaborators", {})) + list(state.get("codeowners", {}))
    names += state.get("repositories", []) + state.get("private_repositories", [])
    return [n for n in names if "/" in n]

def owners(state):
    """Every account the state names: the owner of every repository it names, and its "accounts"."""
    return [r.split("/")[0] for r in repositories(state)] + state.get("accounts", [])

def is_private(state, name):
    return name.lower() in (r.lower() for r in state.get("private_repositories", []))

def strip(state, obj):
    if state.get("strip_repository_url"):
        obj.pop("repository_url", None)
    return obj

def fail(msg):
    sys.stderr.write(msg + "\n")
    sys.exit(1)

def graphql(state, args):
    """The edit-history query: body and paginated body editors."""
    if state.get("fail_graphql"):
        fail("gh: GraphQL unavailable (fake)")
    if args == ["--method", "POST", "--input", "-"]:
        mutation = json.load(sys.stdin)
        if not mutation["query"].startswith("mutation TaskaliskAliasEdit("):
            fail("fake gh: unexpected GraphQL operation on stdin")
        data = mutation["variables"]
        issue_key, issue = next(
            ((key, issue) for key, issue in state["issues"].items()
             if issue.get("node_id") == data["id"]),
            ("", {}),
        )
        if not issue_key:
            fail("gh: no GraphQL issue with the requested node ID")
        repository, number = issue_key.split("#")
        repository_id = state["repository_identities"][repository]["id"]
        issue["body"] = data["body"]
        if state.get("fail_alias_refresh"):
            state.setdefault("fail_paths", {})[f"repos/{repository}"] = "gh: unavailable after alias edit (HTTP 503)"
        save(state)
        if state.get("patch_lost"):
            fail("gh: response lost after updateIssue")
        print(json.dumps({"data": {"updateIssue": {"issue": {
            "id": data["id"],
            "number": int(number),
            "body": data["body"],
            "repository": {"nameWithOwner": repository, "fullDatabaseId": str(repository_id)},
        }}}}))
        return
    variables = {}
    i = 0
    while i < len(args):
        if args[i] in ("-f", "-F") and i + 1 < len(args):
            k, _, v = args[i + 1].partition("=")
            variables[k] = v
            i += 2
        else:
            i += 1
    query = variables.get("query", "")
    if query.startswith("query TaskaliskMainProtection("):
        # The classic protection of the branch $qualified names: "classic_protection" by qualified ref, and
        # "main_classic_protection" for refs/heads/main.
        qualified = variables.get("qualified", "refs/heads/main")
        rule = state.get("classic_protection", {}).get(qualified)
        if rule is None and qualified == "refs/heads/main":
            rule = state.get("main_classic_protection")
        print(json.dumps({"data": {"repository": {"ref": {"branchProtectionRule": rule}}}}))
        return
    if query.startswith("query TaskaliskIssueMetadata("):
        graphql_issue_metadata(state, query, variables)
        return
    if query.startswith("query TaskaliskMergeGate"):
        graphql_merge_gate(state, query, variables)
        return
    connection = re.search(r"\buserContentEdits\s*\(([^()]*)\)", query)
    first = re.search(r"\bfirst\s*:\s*(-?[0-9]+)(?=[\s,]|$)", connection[1]) if connection else None
    if first is None:
        fail("fake gh: expected an integer first argument on userContentEdits")
    requested = int(first[1])
    if requested < 0 or requested > 100:
        if requested < 0:
            kind = "INVALID_PAGINATION"
            message = "`first` on the `userContentEdits` connection cannot be less than zero."
        else:
            kind = "EXCESSIVE_PAGINATION"
            message = (
                f"Requesting {requested} records on the `userContentEdits` connection "
                "exceeds the `first` limit of 100 records."
            )
        suffix = "0" if query.startswith("query TaskaliskEditHistories(") else ""
        key = f"{variables[f'owner{suffix}']}/{variables[f'name{suffix}']}#{variables[f'number{suffix}']}"
        issue = state["issues"].get(key, {})
        body = issue.get("graphql_body", issue.get("body", ""))
        print(json.dumps({
            "data": {"repository": {"issue": {"body": body, "userContentEdits": None}}},
            "errors": [{
                "type": kind,
                "path": ["repository", "issue", "userContentEdits"],
                "message": message,
            }],
        }))
        fail(f"gh: {message}")
    if query.startswith("query TaskaliskEditHistories("):
        rows = {}
        errors = []
        for index in re.findall(r"\br([0-9]+):repository\(", query):
            owner, name, number = (variables[f"{key}{index}"] for key in ("owner", "name", "number"))
            key = f"{owner}/{name}#{number}"
            after = variables.get(f"after{index}")
            issue = graphql_history_page(state, key, requested, after)
            alias = f"r{index}"
            if after and key == state.get("history_alias_error"):
                issue["userContentEdits"] = None
                errors.append({"type": "FORBIDDEN", "path": [alias, "issue", "userContentEdits"]})
            rows[alias] = {"issue": issue}
        fault = state.get("history_batch_fault")
        if fault == "omit":
            rows.pop(next(reversed(rows)))
        elif fault == "wrong-identity":
            rows[next(iter(rows))]["issue"]["number"] += 1
        if errors:
            print(json.dumps({"data": rows, "errors": errors}))
            fail("gh: GraphQL history alias unavailable (fake)")
        print(json.dumps({"data": rows}))
        return
    key = f"{variables['owner']}/{variables['name']}#{variables['number']}"
    issue = graphql_history_page(state, key, requested, variables.get("after"))
    print(json.dumps({"data": {"repository": {"issue": issue}}}))


def graphql_merge_gate(state, query, variables):
    """The merge-gate reads of one pull request (`pull_gate`): its fields, its comments page by page,
    the checks of a commit by oid, or its head alone. With "moved_head", the head-only reread answers
    that head: the head moved during the read. "comments_total" pads the comments with filler."""
    if query.startswith("query TaskaliskMergeGateChecks("):
        repo = f"{variables['owner']}/{variables['name']}".lower()
        gate = next((g for k, g in state.get("pull_gate", {}).items()
                     if k.startswith(repo + "#") and g["head"] == variables["oid"]), None)
        if gate is None:
            print(json.dumps({"data": {"repository": {"object": None}}}))
            return
        print(json.dumps({"data": {"repository": {"object": {
            "oid": gate.get("commit", gate["head"]), "statusCheckRollup": merge_gate_rollup(gate)}}}}))
        return
    key = f"{variables['owner']}/{variables['name']}#{variables['number']}".lower()
    gate = state.get("pull_gate", {}).get(key)
    if gate is None:
        print(json.dumps({"data": {"repository": {"pullRequest": None}},
                          "errors": [{"type": "NOT_FOUND", "path": ["repository", "pullRequest"],
                                      "message": "Could not resolve to a PullRequest"}]}))
        sys.exit(1)
    if query.startswith("query TaskaliskMergeGateHead("):
        print(json.dumps({"data": {"repository": {"pullRequest": {
            "headRefOid": gate.get("moved_head", gate["head"])}}}}))
        return
    comments = [merge_gate_comment(c) for c in gate.get("comments", [])]
    total = max(gate.get("comments_total", len(comments)), len(comments))
    comments += [{"author": {"login": "someone", "__typename": "User"}, "body": f"comment {i}",
                  "isMinimized": False, "lastEditedAt": None} for i in range(len(comments), total)]
    if query.startswith("query TaskaliskMergeGateComments("):
        first = int(re.search(r"comments\(first:(\d+)", query).group(1))
        start = int(variables.get("after") or 0)
        page = comments[start:start + first]
        end = start + len(page)
        reported = gate.get("comments_page_totals", [])
        index = start // first
        repeat = index >= gate.get("comments_repeat_cursor_from", float("inf"))
        print(json.dumps({"data": {"repository": {"pullRequest": {"comments": {
            "totalCount": reported[index] if index < len(reported) else total,
            "pageInfo": {"hasNextPage": repeat or end < total, "endCursor": str(start if repeat else end)},
            "nodes": page}}}}}))
        return
    threads = gate.get("threads", [])
    last = re.search(r"comments\(last:(\d+)\)", query)
    shown = comments[-int(last.group(1)):] if last else comments
    author = gate.get("author", "author")
    errors = {"errors": [{"type": "INTERNAL", "path": ["repository", "pullRequest", "reviewThreads"],
                          "message": "Something went wrong"}]} if gate.get("graphql_errors") else {}
    pr_state = gate.get("state", "OPEN")
    potential_sha = gate.get(
        "potential_merge_sha",
        gate.get("integration_sha") if pr_state == "OPEN" else None,
    )
    merge_sha = gate.get(
        "merge_commit_sha",
        gate.get("integration_sha") if pr_state == "MERGED" else None,
    )
    print(json.dumps({**errors, "data": {"repository": {"pullRequest": {
        "number": int(variables["number"]),
        "author": None if author is None else {"login": author, "__typename": gate.get("author_type", "User")},
        "state": pr_state,
        "isDraft": gate.get("draft", False),
        "isCrossRepository": gate.get("cross_repository", False),
        "headRefOid": gate["head"],
        "baseRefName": gate.get("base", "main"),
        "baseRefOid": gate.get("base_sha"),
        "potentialMergeCommit": None if potential_sha is None else {"oid": potential_sha},
        "mergeCommit": None if merge_sha is None else {"oid": merge_sha},
        "mergeable": gate.get("mergeable", "MERGEABLE"),
        "reviewRequests": {"totalCount": gate.get("review_requests", 0)},
        "reviewThreads": {"totalCount": gate.get("threads_total", len(threads)),
                          "nodes": [{"isResolved": resolved} for resolved in threads]},
        "comments": {"totalCount": total, "nodes": shown},
        "commits": {"nodes": [{"commit": {"oid": gate.get("listed_commit", gate.get("commit", gate["head"])),
                                          "statusCheckRollup": merge_gate_rollup(gate)}}]},
    }}}}))

def issue_comment(state, method, repo, comment_id, args):
    """One REST issue comment: GET reads it; PATCH replaces its body and nothing else."""
    comments = state.setdefault("issue_comments", {})
    comment = comments.get(comment_id)
    if comment is None or not comment.get("issue", "").lower().startswith(repo.lower() + "#"):
        fail("gh: Not Found (HTTP 404)")
    if method == "GET":
        if state.get("comment_get_fail"):
            fail("gh: Bad Gateway (HTTP 502)")
        if "comment_get_fail_after" in state:
            if state["comment_get_fail_after"] <= 0:
                fail("gh: Bad Gateway (HTTP 502)")
            state["comment_get_fail_after"] -= 1
            save(state)
        print(json.dumps(comment_obj(repo, comment)))
        return
    if method == "PATCH":
        if state.get("comment_patch_fail"):
            fail("gh: Bad Gateway (HTTP 502)")
        if "comment_patch_fail_after" in state:
            if state["comment_patch_fail_after"] <= 0:
                fail("gh: Bad Gateway (HTTP 502)")
            state["comment_patch_fail_after"] -= 1
            save(state)
        payload = json.loads(sys.stdin.read())
        comment["body"] = payload["body"]
        if "comment_patch_mismatch" in state:
            comment["body"] = state["comment_patch_mismatch"]
        comments[comment_id] = comment
        save(state)
        if state.get("comment_patch_lost"):
            fail("gh: connection reset after the request was sent (fake)")
        print(json.dumps(comment_obj(repo, comment)))
        return
    fail(f"fake gh: unsupported method {method}")


def comment_obj(repo, comment):
    issue = comment["issue"].split("#", 1)[1]
    author = comment.get("author")
    return {
        "id": comment["id"],
        "body": comment.get("body", ""),
        "user": {"login": author, "type": comment.get("author_type", "User")} if author else None,
        "issue_url": f"https://api.github.com/repos/{repo}/issues/{issue}",
        "html_url": f"https://github.com/{repo}/issues/{issue}#issuecomment-{comment['id']}",
    }


def merge_gate_comment(comment):
    author = None if comment.get("author") is None else {
        "login": comment["author"], "__typename": comment.get("type", "User")}
    return {"author": author, "body": comment["body"], "isMinimized": comment.get("hidden", False),
            "lastEditedAt": comment.get("edited_at")}

def merge_gate_rollup(gate):
    contexts = gate.get("contexts")
    if contexts is None:
        return None

    def context(item):
        if item["kind"] == "status":
            return {"__typename": "StatusContext", "context": item["name"], "state": item["state"],
                    "createdAt": item.get("created")}
        app = item.get("app")
        return {"__typename": "CheckRun", "name": item["name"], "status": item["status"],
                "conclusion": item.get("conclusion"), "startedAt": item.get("started"),
                "completedAt": item.get("completed"),
                "checkSuite": {"app": None if app is None else {"databaseId": app}}}

    return {"contexts": {"totalCount": gate.get("contexts_total", len(contexts)),
                         "nodes": [context(c) for c in contexts]}}

def graphql_issue_metadata(state, query, variables):
    rows = {}
    errors = []
    folded = {key.lower(): key for key in state["issues"]}
    for index in re.findall(r"\br([0-9]+):repository\(", query):
        owner, name, number = (variables[f"{key}{index}"] for key in ("owner", "name", "number"))
        alias = f"r{index}"
        slug = f"{owner}/{name}"
        key = folded.get(f"{slug}#{number}".lower())
        if key is None or is_private(state, slug):
            present = any(repo.lower() == slug.lower() for repo in repositories(state))
            rows[alias] = {"issueOrPullRequest": None} if present and not is_private(state, slug) else None
            path = [alias, "issueOrPullRequest"] if rows[alias] is not None else [alias]
            errors.append({"type": "NOT_FOUND", "path": path, "message": "could not resolve alias"})
            continue
        if state.get("issue_get_returns_list"):
            rows[alias] = {"issueOrPullRequest": []}
            continue
        source = issue_obj(state, key)
        actor = source["user"]
        issue = {
            "__typename": "PullRequest" if "pull_request" in source else "Issue",
            "number": source["number"], "repository": {"nameWithOwner": key.rsplit("#", 1)[0]},
            "title": source["title"], "url": source["html_url"],
            "authorAssociation": source["author_association"],
            "author": {"login": actor["login"], "__typename": actor["type"]} if actor else None,
        }
        if issue["__typename"] == "Issue":
            reason = source["state_reason"]
            issue["issueState"] = source["state"].upper()
            issue["stateReason"] = reason.upper() if isinstance(reason, str) else reason
        else:
            issue["pullRequestState"] = source["state"].upper()
        rows[alias] = {"issueOrPullRequest": issue}
    fault = state.get("metadata_batch_fault")
    if fault == "omit":
        rows.pop(next(reversed(rows)))
    elif fault == "wrong-alias":
        rows["unexpected"] = rows.pop(next(reversed(rows)))
    elif fault == "nested":
        alias = next(iter(rows))
        errors.append({"type": "NOT_FOUND", "path": [alias, "issueOrPullRequest", "author"]})
    output = {"data": rows}
    if errors:
        output["errors"] = errors
    print(json.dumps(output))
    if errors:
        fail("gh: GraphQL metadata could not resolve an alias (fake)")


def graphql_history_page(state, key, requested, after):
    folded = {k.lower(): k for k in state["issues"]}
    key = folded.get(key.lower(), key)
    if key in state.get("fail_graphql_for", []):
        fail(f"gh: GraphQL unavailable for {key} (fake)")
    it = state["issues"].get(key)
    if it is None:
        fail("gh: Could not resolve to an Issue (fake)")
    change = state.get("edit_on_read") or {}
    if change.get("issue") == key:
        reads = state.setdefault("edit_history_reads", {})
        reads[key] = reads.get(key, 0) + 1
        if reads[key] == change["read"]:
            for field in ("body", "editors"):
                if field in change:
                    it[field] = change[field]
        save(state)
        if reads[key] == change["read"] and change.get("fail"):
            fail(f"gh: GraphQL unavailable for {key} on read {reads[key]} (fake)")
    author = author_of(state, it)
    # The creation edit is by the author actor, with the author's own type.
    editors = it.get("editors", [{"login": author, "type": it.get("author_type", "User")}])
    page = min(requested, int(state.get("edits_page_size", 100)))
    start = int(after or 0)
    chunk = editors[start:start + page]
    end = start + len(chunk)
    repeat = state.get("graphql_repeat_cursor")
    has_next = end < len(editors) or bool(repeat)
    cursor = "0" if repeat else (str(end) if chunk else None)
    def node(e):
        if isinstance(e, dict):
            return {"editor": {"login": e.get("login"), "__typename": e.get("type", "User")}}
        return {"editor": {"login": e, "__typename": "User"} if e else None}
    edits = None if state.get("graphql_null_edits") else {
        "pageInfo": {"hasNextPage": has_next, "endCursor": None if state.get("graphql_no_cursor") else cursor},
        "nodes": [node(e) for e in chunk]}
    if edits is not None and "graphql_page_info" in state:
        edits["pageInfo"] = state["graphql_page_info"]
    repo, number = key.rsplit("#", 1)
    return {
        "number": int(number), "repository": {"nameWithOwner": repo},
        "body": it.get("graphql_body", it.get("body", "")), "userContentEdits": edits,
    }

def main(argv):
    with open(os.environ["FAKE_GH_LOG"], "a") as f:
        f.write(json.dumps(argv) + "\n")
    state = load()
    if state.get("record_env"):
        with open(os.environ["FAKE_GH_LOG"] + ".env", "a") as f:
            f.write(json.dumps({k: os.environ.get(k) for k in state["record_env"]}) + "\n")
    if argv[:2] == ["repo", "view"]:
        print(state["home"]); return
    if argv[:2] == ["issue", "list"]:
        out = [dict(issue_obj(state, k), url=issue_obj(state, k)["html_url"]) for k, v in state["issues"].items()
               if k.lower().startswith(state["home"].lower() + "#") and v["state"] == "open"]
        print(json.dumps(out)); return
    if argv[:2] == ["pr", "list"]:
        # Like the real gh, return only the requested --json fields.
        repo = (argv[argv.index("--repo") + 1] if "--repo" in argv else state["home"]).lower()
        failure = state.get("pr_list_failures", {}).get(repo)
        if failure is not None:
            fail(failure)
        prs = state.get("prs_by_repo", {}).get(repo, state.get("prs", []) if repo == state["home"].lower() else [])
        if "--json" in argv and isinstance(prs, list):
            fields = argv[argv.index("--json") + 1].split(",")
            prs = [{k: v for k, v in pr.items() if k in fields} for pr in prs]
        moved = state.get("repository_identity_after_pr_list", {}).get(repo)
        if moved is not None:
            state.setdefault("repository_identities", {})[repo] = moved
            save(state)
        print(json.dumps(prs)); return
    if argv[0] != "api":
        fail(f"fake gh: unsupported command {argv}")
    if argv[1:2] == ["graphql"]:
        graphql(state, argv[2:]); return
    args = []
    skip = False
    for a in argv[1:]:
        if skip:
            skip = False
            continue
        if a in ("--paginate", "--slurp", "--silent"):
            continue
        if a == "-H":
            skip = True
            continue
        args.append(a)
    method = "GET"
    if args[:1] == ["-X"]:
        method, args = args[1], args[2:]
    path = args[0]
    if path in state.get("fail_paths", {}):
        fail(state["fail_paths"][path])
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/issues/comments/(\d+)", path)
    if m:
        issue_comment(state, method, m.group(1), m.group(2), args)
        return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/branches/([^?]+)", path)
    if m:
        # A branch: as "branches" gives it, else unprotected; with "main_ci", main's tip is "a" * 40.
        branch = state.get("branches", {}).get(m.group(1).lower(), {}).get(m.group(2))
        if branch is None:
            branch = {"name": m.group(2), "protected": False, "protection": {
                "enabled": False,
                "required_status_checks": {"enforcement_level": "off", "contexts": [], "checks": []}}}
        if "main_ci" in state and path == f"repos/{state['home']}/branches/main":
            branch = dict(branch, commit={"sha": "a" * 40})
        print(json.dumps(branch))
        return
    if "main_ci" in state and path == f"repos/{state['home']}/rules/branches/main?per_page=100":
        print(json.dumps([state.get("main_rules", [])]))
        return
    check_path = f"repos/{state['home']}/commits/{'a' * 40}/check-runs?per_page=100&filter=latest"
    if "main_ci" in state and path == check_path:
        check = state["main_ci"]
        checks = [] if check == "empty" else [{
            "head_sha": "a" * 40, "id": 1,
            "name": state.get("main_check_name", "fixture"),
            "app": {"id": state.get("main_check_app", 42)},
            "status": "in_progress" if check == "in_progress" else "completed",
            "conclusion": None if check == "in_progress" else check,
        }]
        print(json.dumps([{"total_count": len(checks), "check_runs": checks}]))
        return
    if "main_ci" in state and path == f"repos/{state['home']}/commits/{'a' * 40}/status?per_page=100":
        if "--paginate" not in argv or "--slurp" not in argv:
            fail("fake gh: expected paginated and slurped commit statuses")
        reported = state.get("commit_status")
        if "commit_status_pages" in state:
            print(json.dumps(state["commit_status_pages"]))
            return
        print(json.dumps([{
            "sha": "a" * 40, "state": reported or "pending",
            "total_count": 1 if reported else 0,
            "statuses": [{"state": reported, "context": "fixture"}] if reported else [],
        }]))
        return
    m = re.fullmatch(r"users/([^/]+)", path)
    if m:
        # An account: any owner the state names, or one it lists in "accounts".
        login = next((o for o in owners(state) if o.lower() == m.group(1).lower()), None)
        if login is None:
            fail("gh: Not Found (HTTP 404)")
        print(login if "--jq" in args else json.dumps({"login": login, "type": "User"})); return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)", path)
    if m:
        # A repository: any the state names, unless the token cannot see it.
        identity = state.get("repository_identities", {}).get(m.group(1).lower())
        if identity is not None:
            if "--jq" in args:
                print(identity["full_name"]); return
            identity = dict(identity)
            identity.setdefault("default_branch", state.get("default_branch", "main"))
            print(json.dumps(identity)); return
        name = next((r for r in repositories(state) if r.lower() == m.group(1).lower()), None)
        if name is None or is_private(state, name):
            fail("gh: Not Found (HTTP 404)")
        if "--jq" in args:
            print(name); return
        print(json.dumps({"full_name": name, "default_branch": state.get("default_branch", "main")})); return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/rulesets/(\d+)", path)
    if m:
        ruleset = state.get("ruleset_details", {}).get(m.group(1).lower(), {}).get(m.group(2))
        if ruleset is None:
            fail("gh: Not Found (HTTP 404)")
        print(json.dumps(ruleset))
        return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/rules/branches/([^?]+)\?per_page=100", path)
    if m and m.group(1).lower() in state.get("pull_gate_rules", {}):
        # The active rules of a pull request's base branch, for the merge-gate read.
        print(json.dumps([state["pull_gate_rules"][m.group(1).lower()].get(m.group(2), [])]))
        return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/rules/branches/main", path)
    if m:
        rules = state.get("branch_rules", {}).get(m.group(1).lower())
        if rules is None:
            fail("gh: Not Found (HTTP 404)")
        advance = state.get("advance_rules_after_read", {}).pop(m.group(1).lower(), None)
        if advance is not None:
            state["branch_rules"][m.group(1).lower()] = advance
            save(state)
        print(json.dumps([rules] if "--slurp" in argv else rules))
        return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/pulls/(\d+)", path)
    if m:
        key = f"{m.group(1).lower()}#{m.group(2)}"
        detail = state.get("pull_details", {}).get(key)
        if detail is None:
            fail("gh: Not Found (HTTP 404)")
        print(json.dumps(detail))
        return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/issues/\d+.*", path)
    if m and is_private(state, m.group(1)):
        fail("gh: Not Found (HTTP 404)")
    if path == "user":
        # The authenticated account; an app installation token cannot read it.
        if state.get("writer_fail"):
            fail("gh: Resource not accessible by integration (HTTP 403)")
        print(json.dumps(writer_of(state))); return
    creation = re.fullmatch(r"repos/([^/]+/[^/]+)/issues", path)
    if creation and method == "POST":
        repo = creation.group(1)
        if repo not in repositories(state) or is_private(state, repo):
            fail("gh: Not Found (HTTP 404)")
        payload = json.load(sys.stdin)
        numbers = [int(key.rsplit("#", 1)[-1]) for key in state["issues"]
                   if key.startswith(repo + "#")]
        number = max(numbers, default=0) + 1
        key = f"{repo}#{number}"
        writer = writer_of(state)
        state["issues"][key] = {
            "id": 10000 + number, "state": "open", "title": payload["title"],
            "body": payload["body"], "author": writer["login"],
            "author_type": writer.get("type", "User"),
        }
        if state.get("create_interleave"):
            state["issues"][f"{repo}#{number + 1}"] = {
                "id": 10001 + number, "state": "open", "title": "Concurrent task",
                "body": "somebody else's body",
            }
        save(state)
        if state.get("create_lost"):
            fail("gh: connection reset after the request was sent (fake)")
        print(json.dumps(issue_obj(state, key))); return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/issues\?state=open&per_page=\d+", path)
    if m:
        # The REST list: open issues of that repository, pull requests included, like GitHub.
        if state.get("issues_list_returns_object"):
            print("{}"); return
        if state.get("issues_list_fail_message"):
            message = state["issues_list_fail_message"].replace("{GH_TOKEN}", os.environ.get("GH_TOKEN", "")).replace("{HOME}", os.path.expanduser("~"))
            fail(re.sub(r"\{\$([A-Z_]+)\}", lambda m: os.environ.get(m.group(1), ""), message))
        if state.get("issues_list_silent"):
            return  # nothing on stdout, exit 0
        if "issues_list_pages" in state:
            # Like the real gh, --paginate writes each page's array in turn.
            pages = state["issues_list_pages"] if "--paginate" in argv else state["issues_list_pages"][:1]
            for keys in pages:
                print(json.dumps([issue_obj(state, k) for k in keys]))
            return
        out = [issue_obj(state, k) for k, v in state["issues"].items() if k.lower().startswith(m.group(1).lower() + "#") and v["state"] == "open"]
        if state.get("issues_list_drop_number"):
            out = [{k: v for k, v in o.items() if k != "number"} for o in out]
        print(json.dumps(out)); return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/collaborators/([^/]+)/permission", path)
    if m:
        # collaborators: {slug: [login, ...]} means write; {slug: {login: "triage"}} sets the level.
        table = next((v for k, v in state.get("collaborators", {}).items() if k.lower() == m.group(1).lower()), [])
        perms = table if isinstance(table, dict) else {login: "write" for login in table}
        if m.group(2) in perms:
            print(perms[m.group(2)]); return
        if state.get("collaborators_forbidden"):
            fail("gh: Must have push access to view repository collaborators (HTTP 403)")
        fail("gh: Not Found (HTTP 404)")
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/commits/([^/?]+)", path)
    if m and "/" not in m.group(2):
        # The default-branch commit a published read scope is pinned to.
        branch = state.get("default_branch", "main")
        requested = unquote(m.group(2))
        if requested not in (branch, state.get("published_commit", "a" * 40)):
            fail("gh: Not Found (HTTP 404)")
        commit = state.get("published_commit", "a" * 40)
        tree = state.get("published_tree", "b" * 40)
        print(json.dumps({"sha": commit, "commit": {"tree": {"sha": tree}}})); return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/git/trees/([0-9a-f]{40})", path)
    if m:
        tree = m.group(2)
        root = state.get("published_tree", "b" * 40)
        nested = state.get("published_nested_tree", "c" * 40)
        scope = state.get("published_scope")
        if tree == root:
            entries = []
            if scope is not None or state.get("published_taskalisk") or "published_settings" in state:
                kind = (scope or {}).get("kind", "file")
                if kind == "not-directory":
                    entries.append({"path": ".taskalisk", "mode": "100644", "type": "blob", "sha": "d" * 40, "size": 1})
                else:
                    entries.append({"path": ".taskalisk", "mode": "040000", "type": "tree", "sha": nested})
            print(json.dumps({"sha": tree, "truncated": False, "tree": entries})); return
        if tree == nested:
            entries = []
            if scope is not None:
                kind = scope.get("kind", "file")
                mode = {"file": "100644", "symlink": "120000", "directory": "040000", "submodule": "160000"}.get(kind, "100644")
                typ = {"file": "blob", "symlink": "blob", "directory": "tree", "submodule": "commit"}.get(kind, "blob")
                text = scope.get("text", "")
                raw = text.encode() if isinstance(text, str) else bytes(text)
                entries.append({"path": "scope.toml", "mode": mode, "type": typ, "sha": "e" * 40, "size": len(raw)})
            if "published_settings" in state:
                text = state["published_settings"]
                raw = text.encode() if isinstance(text, str) else bytes(text)
                entries.append({"path": "settings.toml", "mode": "100644", "type": "blob", "sha": "f" * 40, "size": len(raw)})
            print(json.dumps({"sha": tree, "truncated": False, "tree": entries})); return
        fail("gh: Not Found (HTTP 404)")
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/git/blobs/([0-9a-f]{40})", path)
    if m:
        scope = state.get("published_scope") or {}
        text = scope.get("text", "")
        if isinstance(text, list):
            sys.stdout.buffer.write(bytes(text)); return
        sys.stdout.write(text); return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/git/ref/heads/main", path)
    if m:
        sha = state.get("main_revision", {}).get(m.group(1).lower())
        if sha is None:
            fail("gh: Not Found (HTTP 404)")
        print(json.dumps({"ref": "refs/heads/main", "object": {"type": "commit", "sha": sha}})); return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/contents\?ref=[0-9a-f]{40}", path)
    if m:
        entries = state.get("contents_main", {}).get(m.group(1).lower())
        if entries is None:
            fail("gh: Not Found (HTTP 404)")
        print(json.dumps(entries)); return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/contents/([^?]+)(?:\?ref=[0-9a-f]{40})?", path)
    if m:
        advance = state.get("advance_main_on_codeowners_read", {}).pop(m.group(1).lower(), None)
        if advance is not None and "?ref=" in path:
            state["main_revision"][m.group(1).lower()] = advance
            save(state)
        if state.get("contents_fail"):
            fail("gh: Internal Server Error (HTTP 500)")
        text = next((v for k, v in state.get("codeowners", {}).items() if k.lower() == m.group(1).lower()), {}).get(m.group(2))
        if text is None:
            fail("gh: Not Found (HTTP 404)")
        print(text); return
    relation = re.fullmatch(
        r"repos/([^/]+/[^/]+)/issues/(\d+)/(dependencies/blocked_by|sub_issues)\?per_page=100", path
    )
    if relation and method == "GET":
        key = f"{relation.group(1)}#{relation.group(2)}"
        if key not in state["issues"]:
            fail("gh: Not Found (HTTP 404)")
        name = "blocked_by" if relation.group(3) == "dependencies/blocked_by" else "sub_issues"
        pages = state.get("relationship_pages", {}).get(name, {}).get(key)
        if pages is None:
            pages = [state.get(name, {}).get(key, [])]
        for page in pages:
            print(json.dumps([issue_obj(state, target) if isinstance(target, str) else target
                              for target in page]))
        return
    m = re.fullmatch(r"repos/([^/]+/[^/]+)/issues/(\d+)(/dependencies/blocked_by(?:/(\d+))?)?", path)
    if not m:
        fail(f"fake gh: unsupported path {path}")
    key = f"{m.group(1)}#{m.group(2)}"
    key = state.get("moved", {}).get(key, key)
    if key not in state["issues"]:
        # GitHub names are case-insensitive; find the issue under any spelling.
        folded = {k.lower(): k for k in state["issues"]}
        key = folded.get(key.lower(), key)
    if key not in state["issues"]:
        fail("gh: Not Found (HTTP 404)")
    if m.group(3) and state.get("blocked_by_fail"):
        fail("gh: Internal Server Error (HTTP 500)")
    if not m.group(3):
        if method == "GET" and state.get("issue_get_returns_list"):
            print("[]"); return
        change = state.get("edit_on_get") or {}
        if method == "GET" and change.get("issue") == key:
            gets = state.setdefault("issue_gets", {})
            gets[key] = gets.get(key, 0) + 1
            if gets[key] == change["read"]:
                state["issues"][key].update(change.get("set", {}))
                related = change.get("related")
                if related:
                    state["issues"][related["issue"]].update(related["set"])
                operator_file = change.get("revoke_alias_effect_scope")
                if operator_file:
                    with open(operator_file) as settings_file:
                        settings = json.load(settings_file)
                    settings["effect_scope"] = {"owners": [], "repositories": []}
                    with open(operator_file, "w") as settings_file:
                        json.dump(settings, settings_file)
                for name, identity in change.get("repository_identities", {}).items():
                    state.setdefault("repository_identities", {})[name] = identity
                if change.get("remove"):
                    del state["issues"][key]
            save(state)
            if key not in state["issues"]:
                fail("gh: Not Found (HTTP 404)")
        if method == "PATCH":
            if state.get("patch_fail"):
                fail("gh: Bad Gateway (HTTP 502)")
            if "patch_fail_after" in state:
                if state["patch_fail_after"] <= 0:
                    fail("gh: Bad Gateway (HTTP 502)")
                state["patch_fail_after"] -= 1
            payload = json.loads(sys.stdin.read())
            it = state["issues"][key]
            it["body"] = payload["body"]
            it.pop("graphql_body", None)
            # GitHub records the edit under the authenticated account: the body's edit history gains it.
            writer = writer_of(state)
            it.setdefault("editors", [{"login": author_of(state, it), "type": it.get("author_type", "User")}])
            it["editors"].append({"login": writer["login"], "type": writer.get("type", "User")})
            save(state)
            if state.get("patch_lost"):
                fail("gh: connection reset after the request was sent (fake)")
            print("{}"); return
        if "--jq" in args and args[args.index("--jq") + 1] == ".id":
            print(state["issues"][key]["id"]); return
        print(json.dumps(issue_obj(state, key))); return
    by_id = {v["id"]: k for k, v in state["issues"].items()}
    deps = state["blocked_by"].setdefault(key, [])
    if method == "GET":
        print(json.dumps([strip(state, issue_obj(state, b)) for b in deps])); return
    if method == "POST":
        field = next(a for a in args if a.startswith("issue_id="))
        parent = by_id[int(field.split("=", 1)[1])]
        if parent not in deps:
            deps.append(parent)
        save(state); print("{}"); return
    if method == "DELETE":
        parent = by_id[int(m.group(4))]
        if parent in deps:
            deps.remove(parent)
        save(state); return
    fail(f"fake gh: unsupported method {method}")

main(sys.argv[1:])
