DATABASE_URL ?= postgres://tabula:tabula@localhost:5433/tabula

.PHONY: dev db db-stop

# Start Postgres, then the API (port 8787) and the web app (http://localhost:5173).
dev: db
	DATABASE_URL=$(DATABASE_URL) npm run dev

db:
	docker compose up -d --wait db

db-stop:
	docker compose stop db
