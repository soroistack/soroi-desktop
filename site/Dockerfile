# Builds the pre-rendered site and serves the static files. .github/workflows/site.yml builds it with site/ as the root.
FROM node:22-bookworm-slim AS build
WORKDIR /app
RUN corepack enable
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY . .
RUN pnpm build

FROM joseluisq/static-web-server:2
COPY --from=build /app/dist/client /public
COPY sws.toml /etc/sws.toml
ENV SERVER_CONFIG_FILE=/etc/sws.toml
EXPOSE 3000
