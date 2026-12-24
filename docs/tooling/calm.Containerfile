# check=skip=InvalidDefaultArgInFrom
# The FINOS CALM CLI with a browser, to check the model and draw the diagrams. calm.sh builds it from versions.env, and
# always gives NODE_IMAGE (so the check on line 1 is skipped). It is not published.
ARG NODE_IMAGE
# hadolint ignore=DL3006
FROM ${NODE_IMAGE}
ARG CALM_CLI_VERSION
RUN apk add --no-cache chromium font-noto \
 && npm install --global --no-fund --no-audit --no-update-notifier "@finos/calm-cli@${CALM_CLI_VERSION}" \
 && npm cache clean --force
ENV HOME=/tmp npm_config_update_notifier=false
# node
USER 1000:1000
WORKDIR /work
ENTRYPOINT ["calm"]
