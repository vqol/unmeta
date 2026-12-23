.class enum La/b/Kind;
.super Ljava/lang/Enum;
.source "All.java"


# annotations
.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "La/b/Kind;",
        ">;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[La/b/Kind;

.field public static final enum A:La/b/Kind;

.field public static final enum B:La/b/Kind;

.field public static final enum C:La/b/Kind;


# direct methods
.method private static synthetic $values()[La/b/Kind;
    .locals 3

    .line 9
    sget-object v0, La/b/Kind;->A:La/b/Kind;

    sget-object v1, La/b/Kind;->B:La/b/Kind;

    sget-object v2, La/b/Kind;->C:La/b/Kind;

    filled-new-array {v0, v1, v2}, [La/b/Kind;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .locals 3

    .line 9
    new-instance v0, La/b/Kind;

    const-string v1, "A"

    const/4 v2, 0x0

    invoke-direct {v0, v1, v2}, La/b/Kind;-><init>(Ljava/lang/String;I)V

    sput-object v0, La/b/Kind;->A:La/b/Kind;

    new-instance v0, La/b/Kind$1;

    const-string v1, "B"

    const/4 v2, 0x1

    invoke-direct {v0, v1, v2}, La/b/Kind$1;-><init>(Ljava/lang/String;I)V

    sput-object v0, La/b/Kind;->B:La/b/Kind;

    new-instance v0, La/b/Kind;

    const-string v1, "C"

    const/4 v2, 0x2

    invoke-direct {v0, v1, v2}, La/b/Kind;-><init>(Ljava/lang/String;I)V

    sput-object v0, La/b/Kind;->C:La/b/Kind;

    invoke-static {}, La/b/Kind;->$values()[La/b/Kind;

    move-result-object v0

    sput-object v0, La/b/Kind;->$VALUES:[La/b/Kind;

    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .locals 0
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x1000,
            0x1000
        }
        names = {
            "$enum$name",
            "$enum$ordinal"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()V"
        }
    .end annotation

    .line 9
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    return-void
.end method

.method public static valueOf(Ljava/lang/String;)La/b/Kind;
    .locals 1
    .param p0, "name"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8000
        }
        names = {
            "name"
        }
    .end annotation

    .line 9
    const-class v0, La/b/Kind;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, La/b/Kind;

    return-object v0
.end method

.method public static values()[La/b/Kind;
    .locals 1

    .line 9
    sget-object v0, La/b/Kind;->$VALUES:[La/b/Kind;

    invoke-virtual {v0}, [La/b/Kind;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [La/b/Kind;

    return-object v0
.end method


# virtual methods
.method z()I
    .locals 1

    .line 9
    const/4 v0, 0x1

    return v0
.end method
