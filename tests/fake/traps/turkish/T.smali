.class public LT;
.super Ljava/lang/Object;
.method public static show(Ljava/lang/String;)Ljava/lang/String;
    .locals 0
    invoke-virtual {p0}, Ljava/lang/String;->toUpperCase()Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method
.method public static test()V
    .locals 1
    const-string v0, "title"
    invoke-static {v0}, LT;->show(Ljava/lang/String;)Ljava/lang/String;
    return-void
.end method
