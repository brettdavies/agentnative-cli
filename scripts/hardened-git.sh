#!/usr/bin/env bash
# Sourced by the scripts that read agentnative-site. Every git call runs hardened:
# user and system git config disabled, credential prompts off, the
# SSH/proxy/askpass/exec-path overrides, template directory, config from the
# environment, and git-dir/work-tree/index/object-store/common-dir paths stripped,
# and the five `-c` flags below. tests/sync_web_audit.rs pins that surface.

GIT_HARDEN_FLAGS=(
  -c credential.helper=
  -c core.askPass=
  -c protocol.allow=never
  -c protocol.https.allow=always
  -c http.followRedirects=false
)

hardened_git() {
  env -u GIT_SSH -u GIT_SSH_COMMAND -u GIT_PROXY_COMMAND -u GIT_ASKPASS -u GIT_EXEC_PATH \
    -u GIT_TEMPLATE_DIR -u GIT_CONFIG_COUNT -u GIT_CONFIG_PARAMETERS \
    -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE -u GIT_OBJECT_DIRECTORY -u GIT_COMMON_DIR \
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null GIT_TERMINAL_PROMPT=0 \
    git "${GIT_HARDEN_FLAGS[@]}" "$@"
}
