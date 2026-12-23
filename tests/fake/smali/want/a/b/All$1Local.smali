.class La/b/All$1Local;
.super Ljava/lang/Object;
.source "All.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = La/b/All;->run()V
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = "Local"
.end annotation


# direct methods
.method constructor <init>(La/b/All;)V
    .locals 0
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
    .local p0, "this":La/b/All$1Local;, "La/b/All$1Local;"
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method
