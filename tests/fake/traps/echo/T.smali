.class public LT;
.super Ljava/lang/Object;

.method public static show(Ljava/lang/String;)Ljava/lang/String;
    .locals 3
    const/4 v0, 0x0
    invoke-virtual {p0, v0}, Ljava/lang/String;->substring(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static test(I)V
    .locals 4
    const-string v0, "plain"
    invoke-static {v0}, LT;->show(Ljava/lang/String;)Ljava/lang/String;
    return-void
.end method
