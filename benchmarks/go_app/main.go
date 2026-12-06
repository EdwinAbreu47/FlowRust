package main

import (
	"net/http"

	"github.com/gin-gonic/gin"
	"github.com/glebarez/sqlite"
	"gorm.io/gorm"
	"gorm.io/gorm/logger"
)

type BenchItem struct {
	ID         int64  `gorm:"primaryKey" json:"id"`
	Title      string `gorm:"not null" json:"title"`
	PriceCents int64  `gorm:"not null" json:"price_cents"`
}

type CreateBenchItemDto struct {
	Title      string `json:"title" binding:"required,min=3"`
	PriceCents int64  `json:"price_cents" binding:"required,gte=1,lte=1000000"`
}

func main() {
	gin.SetMode(gin.ReleaseMode)
	db, err := gorm.Open(sqlite.Open("bench_go.db"), &gorm.Config{
		Logger: logger.Default.LogMode(logger.Silent),
	})
	if err != nil {
		panic(err)
	}
	if err := db.AutoMigrate(&BenchItem{}); err != nil {
		panic(err)
	}

	r := gin.New()
	r.GET("/api/v1/bench/ping", func(c *gin.Context) {
		c.JSON(http.StatusOK, gin.H{"ok": true, "framework": "Go (Gin + GORM)"})
	})

	r.POST("/api/v1/bench/items", func(c *gin.Context) {
		var dto CreateBenchItemDto
		if err := c.ShouldBindJSON(&dto); err != nil {
			c.JSON(http.StatusUnprocessableEntity, gin.H{"error": err.Error()})
			return
		}
		item := BenchItem{Title: dto.Title, PriceCents: dto.PriceCents}
		if err := db.Create(&item).Error; err != nil {
			c.JSON(http.StatusInternalServerError, gin.H{"error": err.Error()})
			return
		}
		c.JSON(http.StatusCreated, item)
	})

	if err := r.Run("127.0.0.1:3105"); err != nil {
		panic(err)
	}
}
