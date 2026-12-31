FROM node:22-slim AS build
WORKDIR /app
COPY package.json package-lock.json ./
COPY apps/web/package.json apps/web/
COPY server/signaling/package.json server/signaling/
RUN npm ci
COPY apps/web apps/web
COPY server/signaling server/signaling
RUN npm run build

FROM node:22-slim
WORKDIR /app
ENV NODE_ENV=production
COPY package.json package-lock.json ./
COPY apps/web/package.json apps/web/
COPY server/signaling/package.json server/signaling/
RUN npm ci --omit=dev --workspace @nexora/signaling
COPY --from=build /app/server/signaling/dist server/signaling/dist
COPY --from=build /app/apps/web/dist apps/web/dist
USER node
EXPOSE 8787
CMD ["node", "server/signaling/dist/index.js"]
