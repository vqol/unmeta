.class La/b/All$In$Deep;
.super Ljava/lang/Object;
.source "All.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = La/b/All$In;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x2
    name = "Deep"
.end annotation


# direct methods
.method private constructor <init>(La/b/All$In;)V
    .locals 0
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x1010
        }
        names = {
            "this$0"
        }
    .end annotation

    .line 33
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method
