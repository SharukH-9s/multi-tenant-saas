# Build from the workspace root:
#   docker build -f apps/web/Dockerfile -t portfolio-web .

FROM node:22-alpine AS build
WORKDIR /app
COPY apps/web/package.json apps/web/package-lock.json ./
RUN npm ci
COPY apps/web/ ./
RUN npm run build

FROM nginx:1.27-alpine AS runtime
RUN mkdir -p /etc/nginx/snippets
COPY apps/web/nginx-security-headers.conf /etc/nginx/snippets/security-headers.conf
COPY apps/web/nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=build /app/dist /usr/share/nginx/html
EXPOSE 80
