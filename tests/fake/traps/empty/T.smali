.class public LT;
.super Ljava/lang/Object;
.method public static show([C)Ljava/lang/String;
    .locals 1
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, p0}, Ljava/lang/String;-><init>([C)V
    return-object v0
.end method
.method public static test()V
    .locals 1
    const/4 v0, 0x0
    new-array v0, v0, [C
    invoke-static {v0}, LT;->show([C)Ljava/lang/String;
    return-void
.end method
