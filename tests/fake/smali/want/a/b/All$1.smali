.class La/b/All$1;
.super Ljava/lang/Object;
.source "All.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = La/b/All;->run()V
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = null
.end annotation


# instance fields
.field hi:I


# direct methods
.method constructor <init>(La/b/All;)V
    .locals 1
    .param p1, "this$0"    # La/b/All;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8010
        }
        names = {
            "this$0"
        }
    .end annotation

    .line 32
    .local p0, "this":La/b/All$1;, "La/b/All$1;"
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    sget v0, La/b/All;->seven:I

    iput v0, p0, La/b/All$1;->hi:I

    return-void
.end method
