from contextlib import asynccontextmanager
import aiosqlite
from fastapi import FastAPI
from fastapi.responses import JSONResponse
from pydantic import BaseModel, Field

DB_PATH = "bench_fastapi.db"


class CreateBenchItemDto(BaseModel):
    title: str = Field(min_length=3)
    price_cents: int = Field(ge=1, le=1_000_000)


@asynccontextmanager
async def lifespan(app: FastAPI):
    app.state.db = await aiosqlite.connect(DB_PATH)
    await app.state.db.execute(
        "CREATE TABLE IF NOT EXISTS bench_items (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, price_cents INTEGER NOT NULL)"
    )
    await app.state.db.commit()
    yield
    await app.state.db.close()


app = FastAPI(lifespan=lifespan)


@app.get("/api/v1/bench/ping")
async def ping():
    return {"ok": True, "framework": "FastAPI"}


@app.post("/api/v1/bench/items", status_code=201)
async def create_item(dto: CreateBenchItemDto):
    cursor = await app.state.db.execute(
        "INSERT INTO bench_items (title, price_cents) VALUES (?, ?)",
        (dto.title, dto.price_cents),
    )
    await app.state.db.commit()
    return JSONResponse(
        status_code=201,
        content={"id": cursor.lastrowid, "title": dto.title, "price_cents": dto.price_cents},
    )
