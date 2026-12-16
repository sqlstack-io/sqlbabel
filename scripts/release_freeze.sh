#!/usr/bin/env bash
# Keep releasable pull requests from landing ahead of a queued release pull request, which would
# make it stale: its merge group would fail "Release PR is current" until each of them had landed
# and Release Please had refreshed it. When the release pull request's own merge group holds
# releasable commits queued ahead of the release commit (ones Release Please lists in the
# changelog, or breaking changes), their pull requests are labelled and taken out of the queue, so
# the release merges first. They go back in the queue once no release pull request is queued.
#
#   release_freeze.sh relevant BASE HEAD  print the commits in BASE..HEAD that change the release
#   release_freeze.sh hold BASE HEAD      from the target branch, for the release's group: label and
#                                         take out of the queue the releasable pull requests
#                                         queued ahead of it
#   release_freeze.sh requeue             once no release pull request is queued, put held pull
#                                         requests back in the merge queue
#
# Neither stops a merge or a release when GitHub cannot answer: each warns and leaves the queue as
# it is. Run from a checkout holding BASE and HEAD, with GH_TOKEN and GITHUB_REPOSITORY set.
set -euo pipefail

readonly LABEL="release-freeze"
readonly RELEASE_LABEL="autorelease: pending"

relevant() {
  python3 -m scripts.list_release_pr_changes --base "$1" --head "$2"
}

hold() {
  local base="$1" head="$2" number release changes pr entry id in_queue
  # A draft release pull request is on hold, so nothing waits for it.
  if ! number="$(gh pr list --repo "${GITHUB_REPOSITORY}" --state open --label "${RELEASE_LABEL}" \
    --json number,isDraft --jq 'map(select(.isDraft | not)) | .[0].number // empty')"; then
    echo "::warning::Could not read the release pull request; not holding"
    return 0
  fi
  [[ -n "${number}" ]] || return 0
  # This runs beside the group's other checks; once the release has left the queue, the pull
  # requests ahead of it should simply merge, and any held earlier go back.
  entry="$(queue_entry "${number}")" || return 0
  if [[ "${entry#* }" != "true" ]]; then
    requeue
    return 0
  fi
  # The release commit is the squashed release pull request; commits before it in the group were
  # queued ahead of it, and those after it land after it.
  release="$(git log --format='%H %s' "${base}..${head}" \
    | { grep -E "^[0-9a-f]+ .*\(#${number}\)$" || true; } | head -n 1 | cut -d' ' -f1)"
  [[ -n "${release}" ]] || return 0
  # The group base can be the release's parent. Only the checked-out target branch has landed.
  if ! changes="$(relevant HEAD "${release}^")"; then
    echo "::warning::Could not list the releasable commits queued ahead of release pull request" \
      "#${number}; they stay queued"
    return 0
  fi
  while read -r pr; do
    [[ -n "${pr}" ]] || continue
    # One already out of the queue was taken out for its own reasons; requeue must not return it.
    entry="$(queue_entry "${pr}")" || continue
    read -r id in_queue <<< "${entry}"
    [[ "${in_queue}" == "true" ]] || continue
    if ! gh api --method POST "repos/${GITHUB_REPOSITORY}/issues/${pr}/labels" \
      -f "labels[]=${LABEL}" > /dev/null; then
      echo "::warning::Could not label #${pr} ${LABEL}; it stays queued ahead of the release"
      continue
    fi
    # shellcheck disable=SC2016 # GraphQL variables, not shell ones
    if ! gh api graphql -f id="${id}" \
      -f query='mutation($id: ID!) { dequeuePullRequest(input: {id: $id}) { clientMutationId } }' \
      > /dev/null; then
      echo "::warning::Could not take #${pr} out of the merge queue; it stays ahead of the release"
      continue
    fi
    echo "Held #${pr}, queued ahead of release pull request #${number}, until the release merges" \
      >> "${GITHUB_STEP_SUMMARY:-/dev/stderr}"
  done < <({ grep -Eo '\(#[0-9]+\)$' <<< "${changes}" || true; } | tr -d '(#)' | sort -u)
  # Should the release have left the queue meanwhile, no later push to main may come to return them.
  requeue
}

# Prints pull request $1's node id and whether it is in the merge queue; warns when it cannot tell.
queue_entry() {
  local pr="$1"
  # shellcheck disable=SC2016 # GraphQL variables, not shell ones
  gh api graphql -F number="${pr}" -f owner="${GITHUB_REPOSITORY%/*}" \
    -f name="${GITHUB_REPOSITORY#*/}" -f query='query($owner: String!, $name: String!, $number: Int!) {
      repository(owner: $owner, name: $name) { pullRequest(number: $number) { id isInMergeQueue } } }' \
    --jq '.data.repository.pullRequest | "\(.id) \(.isInMergeQueue)"' \
    || { echo "::warning::Could not read #${pr}; not holding it" >&2; return 1; }
}

requeue() {
  local release_queued held number head draft
  # shellcheck disable=SC2016 # GraphQL variables, not shell ones
  if ! release_queued="$(gh api graphql -f owner="${GITHUB_REPOSITORY%/*}" \
    -f name="${GITHUB_REPOSITORY#*/}" -f query='query($owner: String!, $name: String!) {
      repository(owner: $owner, name: $name) {
        pullRequests(states: OPEN, labels: ["autorelease: pending"], first: 5) { nodes { isInMergeQueue } }
      } }' --jq '[.data.repository.pullRequests.nodes[] | select(.isInMergeQueue)] | length')"; then
    echo "::warning::Could not tell whether a release pull request is queued; held pull requests wait"
    return 0
  fi
  (( release_queued == 0 )) || return 0
  # The issues list, not search: a label added seconds ago is not in the search index yet.
  if ! held="$(gh api "repos/${GITHUB_REPOSITORY}/issues?labels=${LABEL}&state=open&per_page=100" \
    --jq '.[] | select(.pull_request) | .number')"; then
    echo "::warning::Could not list the pull requests held for the release"
    return 0
  fi
  # The label comes off only once a pull request is back in the queue, so a failure here leaves
  # it for the next run. A draft has no queue to go back to.
  while read -r number; do
    [[ -n "${number}" ]] || continue
    if ! read -r head draft < <(gh api "repos/${GITHUB_REPOSITORY}/pulls/${number}" \
      --jq '"\(.head.sha) \(.draft)"'); then
      echo "::warning::Could not read #${number}; it stays held"
      continue
    fi
    if [[ "${draft}" == "false" ]] && ! gh pr merge "${number}" --repo "${GITHUB_REPOSITORY}" \
      --auto --squash --match-head-commit "${head}"; then
      echo "::warning::Could not put #${number} back in the merge queue; it stays held"
      continue
    fi
    gh pr edit "${number}" --repo "${GITHUB_REPOSITORY}" --remove-label "${LABEL}" > /dev/null \
      || echo "::warning::Could not remove ${LABEL} from #${number}"
    [[ "${draft}" == "true" ]] \
      || echo "Put #${number} back in the merge queue" >> "${GITHUB_STEP_SUMMARY:-/dev/stderr}"
  done <<< "${held}"
}

case "${1:-}" in
  relevant) relevant "$2" "$3" ;;
  hold) hold "$2" "$3" ;;
  requeue) requeue ;;
  *)
    echo "usage: $0 relevant BASE HEAD | hold BASE HEAD | requeue" >&2
    exit 2
    ;;
esac
