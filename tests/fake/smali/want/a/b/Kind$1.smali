.class final enum La/b/Kind$1;
.super La/b/Kind;
.source "All.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = La/b/Kind;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4010
    name = null
.end annotation


# direct methods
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

    .line 9
    invoke-direct {p0, p1, p2}, La/b/Kind;-><init>(Ljava/lang/String;I)V

    return-void
.end method


# virtual methods
.method z()I
    .locals 1

    .line 9
    const/4 v0, 0x2

    return v0
.end method
