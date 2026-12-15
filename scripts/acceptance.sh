#!/usr/bin/env bash
#
# End-to-end acceptance script against a running server with a live LLM provider.
#
# Usage:
#   BASE_URL=http://127.0.0.1:3000 bash scripts/acceptance.sh
set -euo pipefail

BASE_URL="${BASE_URL:-http://127.0.0.1:3000}"
EMAIL="${EMAIL:-acceptance-$(date +%s)@example.com}"
PASSWORD="${PASSWORD:-very-long-password-123}"
COOKIES="$(mktemp)"
trap 'rm -f "$COOKIES"' EXIT

step() { printf '\n== %s\n' "$*"; }
fail() { printf 'FAILED: %s\n' "$*" >&2; exit 1; }

# Send an HTTP request and return raw JSON response body.
request_api() {
  local method="$1" path="$2" body="${3:-}"
  local args=(-sS -m 600 -b "$COOKIES" -c "$COOKIES" -X "$method" "$BASE_URL$path" -H 'Accept: application/json')
  [ -n "$body" ] && args+=(-H 'Content-Type: application/json' -d "$body")
  local response
  response="$(curl "${args[@]}")" || { printf '   curl error (code %s) for %s %s\n' "$?" "$method" "$path" >&2; return 1; }
  printf '%s' "$response"
}

# Send an HTTP request and fail if the top-level payload contains an API error envelope.
request_required() {
  local method="$1" path="$2" body="${3:-}"
  local response
  response="$(request_api "$method" "$path" "$body")" || fail "unable to call $method $path"
  if printf '%s' "$response" | python3 -c "
import json, sys
try:
    payload = json.load(sys.stdin)
except Exception:
    sys.exit(1)
sys.exit(0 if isinstance(payload, dict) and 'error' in payload else 1)
"; then
    printf '   API returned error: %s\n' "$(printf '%s' "$response" | head -c 600)" >&2
    return 1
  fi
  printf '%s' "$response"
}

json_extract() { python3 -c "import sys,json;d=json.load(sys.stdin);print($1)" 2>/dev/null; }

step "1/8 System health"
request_api GET /readyz | grep -q '"status":"ready"' || fail "server is not ready"
request_api GET /api/system/status | grep -q '"ready":true' || fail "catalog is not ready"

step "2/8 Register and authenticate user"
request_api POST /api/auth/register "{\"email\":\"$EMAIL\",\"password\":\"$PASSWORD\",\"name\":\"Acceptance\"}" >/dev/null || true
request_api POST /api/auth/login "{\"email\":\"$EMAIL\",\"password\":\"$PASSWORD\"}" | grep -q '"id"' || fail "login failed"
echo "   authenticated: $EMAIL"
STATUS=$(request_api GET /api/auth/me | json_extract "d['user']['approvalStatus']")
[ "$STATUS" = "approved" ] || fail "Account $EMAIL is pending admin approval. Approve via admin UI and rerun with EMAIL=$EMAIL."

step "3/8 Create company workspace (with 11 agents + knowledge ACL)"
COMPANY=$(request_api POST /api/companies '{"name":"Acceptance Company"}')
COMPANY_ID=$(printf '%s' "$COMPANY" | json_extract "d['company']['id']")
[ -n "$COMPANY_ID" ] || fail "failed to create company: $COMPANY"
echo "   companyId=$COMPANY_ID"

step "4/8 Verify seeded agent team"
TEAM=$(request_api GET "/api/companies/$COMPANY_ID/team")
AGENT_COUNT=$(printf '%s' "$TEAM" | json_extract "len(d['members'])")
echo "   agent count: $AGENT_COUNT"
[ "$AGENT_COUNT" = "11" ] || fail "expected 11 agents, got $AGENT_COUNT"

step "5/8 Create conversation and complete brief with Leader"
CONV=$(request_api POST "/api/companies/$COMPANY_ID/conversations" '{"title":"Q4 Campaign"}')
CONV_ID=$(printf '%s' "$CONV" | json_extract "d['conversation']['id']")
[ -n "$CONV_ID" ] || fail "failed to create conversation"

BRIEF='Complete brief: goal increase Sapa POS trial signups by 30% in Q4; KPI 150 qualified leads per month with CPL under 120,000 VND; scope Facebook and SEO only, no TikTok; deadline 2026-12-31; budget 80M VND ad spend; constraints: never use unapproved customer photos and preserve current brand voice.'
REPLY=$(request_api POST "/api/conversations/$CONV_ID/messages" "$(python3 -c "
import json,sys
print(json.dumps({'content': sys.argv[1]}))" "$BRIEF")")
BRIEF_COMPLETE=$(printf '%s' "$REPLY" | json_extract "d['briefComplete']")
echo "   briefComplete=$BRIEF_COMPLETE"
[ "$BRIEF_COMPLETE" = "True" ] || fail "Leader did not mark brief complete: $(printf '%s' "$REPLY" | head -c 400)"

step "6/8 Generate Markdown execution plan"
PLAN=$(request_required POST "/api/conversations/$CONV_ID/plan" '{}') || fail "POST /plan failed"
TASK_COUNT=$(printf '%s' "$PLAN" | json_extract "len(d['tasks'])")
if [ -z "$TASK_COUNT" ] || [ "$TASK_COUNT" = "0" ]; then
  echo "   response: $(printf '%s' "$PLAN" | head -c 600)"
  fail "Leader did not produce a parseable Markdown plan table"
fi
echo "   plan tasks: $TASK_COUNT"
printf '%s' "$PLAN" | python3 -c "
import json,sys
d=json.load(sys.stdin)
for t in d['tasks']:
    print('   -', t['title'], '->', t['assigneeRole'], '(after:', ', '.join(t['dependsOn']) or 'none', ')')
"

step "7/8 Execute plan with specialist agents"
RUN_RESULT=$(request_required POST "/api/conversations/$CONV_ID/run" '{}') || fail "POST /run failed"
printf '%s' "$RUN_RESULT" | python3 -c "
import json,sys
d=json.load(sys.stdin)
s=d['summary']
print('   completed:', s['completed'], '| blocked:', s['blocked'], '| failed:', s['failed'])
print('   review verdict:', d['review']['verdict'])
"
COMPLETED=$(printf '%s' "$RUN_RESULT" | json_extract "d['summary']['completed']")
[ -n "$COMPLETED" ] || fail "unable to parse run result"

step "8/8 Generate 7-section final report"
REPORT=$(request_required POST "/api/conversations/$CONV_ID/report" '{}') || fail "POST /report failed"
printf '%s' "$REPORT" | python3 -c "
import json,sys
d=json.load(sys.stdin)
md=d['markdown']
missing=[n for n in range(1,8) if f'## {n}.' not in md]
if missing:
    print('   MISSING sections:', missing); sys.exit(1)
print('   all 7 sections present · length', len(md), 'chars · artifact', d['artifactId'])
" || fail "report did not include all 7 sections"

COSTS=$(request_api GET "/api/companies/$COMPANY_ID/costs")
printf '%s' "$COSTS" | python3 -c "
import json,sys
d=json.load(sys.stdin)
t=d['totals']
print('   recorded cost:', t['costUsd'], 'USD ·', t['tokensIn']+t['tokensOut'], 'tokens ·', t['runs'], 'runs')
"

printf '\nAcceptance test PASSED with live LLM\n'
