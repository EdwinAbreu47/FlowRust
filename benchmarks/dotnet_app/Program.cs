using System.ComponentModel.DataAnnotations;
using Microsoft.EntityFrameworkCore;

var builder = WebApplication.CreateBuilder(args);
builder.Logging.ClearProviders();
builder.WebHost.UseUrls("http://127.0.0.1:3104");

builder.Services.AddDbContext<BenchDbContext>(opt =>
    opt.UseSqlite("Data Source=bench_dotnet.db"));

var app = builder.Build();

using (var scope = app.Services.CreateScope())
{
    var db = scope.ServiceProvider.GetRequiredService<BenchDbContext>();
    db.Database.EnsureCreated();
}

app.MapGet("/api/v1/bench/ping", () =>
    Results.Ok(new { ok = true, framework = ".NET 10 + EF Core" }));

app.MapPost("/api/v1/bench/items", async (CreateBenchItemDto dto, BenchDbContext db) =>
{
    var results = new List<ValidationResult>();
    if (!Validator.TryValidateObject(dto, new ValidationContext(dto), results, true))
    {
        return Results.UnprocessableEntity(results);
    }

    var entity = new BenchItem
    {
        Title = dto.title,
        PriceCents = dto.price_cents
    };
    db.Items.Add(entity);
    await db.SaveChangesAsync();

    return Results.Created($"/api/v1/bench/items/{entity.Id}", new
    {
        id = entity.Id,
        title = entity.Title,
        price_cents = entity.PriceCents
    });
});

app.Run();

public sealed class BenchItem
{
    public long Id { get; set; }
    public string Title { get; set; } = "";
    public long PriceCents { get; set; }
}

public sealed class CreateBenchItemDto
{
    [Required, MinLength(3)]
    public string title { get; set; } = "";

    [Range(1, 1000000)]
    public long price_cents { get; set; }
}

public sealed class BenchDbContext : DbContext
{
    public BenchDbContext(DbContextOptions<BenchDbContext> options) : base(options) { }
    public DbSet<BenchItem> Items => Set<BenchItem>();
}
