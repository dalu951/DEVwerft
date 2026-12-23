FROM node:24-alpine
WORKDIR /app
COPY . .
RUN if [ -f package-lock.json ]; then npm ci --ignore-scripts; fi \
  && npm run build --if-present \
  && npm prune --omit=dev --ignore-scripts \
  && mkdir -p /data && chown node:node /data
ENV HOST=0.0.0.0 PORT=3000 DATA_DIR=/data
VOLUME /data
USER node
CMD ["node", "server/main.js"]
